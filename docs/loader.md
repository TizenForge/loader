# How the loader works

The loader follows the rules of `ld.so`. The sections [Libraries](#libraries), [dlclose](#dlclose) and [Programs](#programs) have only the differences and the problems that are hard to find. [How an app starts](#how-an-app-starts) describes the steps from the package to your code.

## How an app starts

On Tizen 4 and newer, the package contains `bin/TizenForge.Loader.dll` and the CoreCLR host `bin/tfdotnet`. Every app uses the same host files. The manifest sets `exec="TizenForge.Loader.dll"` and gives the library name in the app metadata:

```xml
<metadata key="tizenforge.loader.library" value="libhello.so"/>
```

Tizen starts the host with the app ID in `AUL_APPID`. The host reads the manifest, then calls `TizenForge.Loader.Run` with that library name. `tfdotnet` starts `TizenForge.Loader.dll` with the runtime of the TV in the root service and in the privilege switch. It finds a runtime that has `libcoreclr.so` and `System.Private.CoreLib.dll` under `/usr/share/dotnet/shared/Microsoft.NETCore.App`, `/usr/share/dotnet.tizen/netcoreapp` or `/usr/share/dotnet.tizen`, picks the newest version, and calls the CoreCLR hosting API. It needs no `corerun` or `.NET` program of the TV. `Loader.Run` maps `libtfloader.so` from its file and starts it. For a context other than `owner`, the host starts `libtfroot.so` first. The loader then loads `libhello.so` from the package and calls its function `tizenforge_app_main`.

On Tizen 3, the package contains the native host `bin/libtfhost.so` and the executable `bin/tfhost`. The manifest sets `exec="libtfhost.so"` with `type="capp"` and `api-version="3.0"`. `launchpad-loader` loads `libtfhost.so`, calls its `main` symbol, and passes the app ID in `AUL_APPID`. The host reads the manifest and loads `libhello.so` from `res/app` with `dlopen` of the TV glibc. It then calls `tizenforge_app_main`. Tizen 3 uses no .NET host and no `libtfloader.so`. For a context other than `owner`, the host starts `libtfroot.so` first.

The host also starts a library from a root shell with `--library` or `--appid`, and with `--base-dir`, `--data-dir`, `--context` and arguments after `--`. On Tizen 3, `bin/tfhost` is this host.

When a USB drive has the folder `tizenforge-logs` at the start of an app, the loader starts `tail`, which copies the logs of the app to `tizenforge-logs/<package>.log` on the drive while the app runs. The logs are `host.log`, `<package>.log` and `art.log` in the data folder. Each start adds to the file. A person can thus read the logs of a TV without root. The app needs the privilege `externalstorage`.

A check without root cannot read `host.log`. For such a check, the metadata key `tizenforge.loader.trace` gives the path of a request file in the SDK staging folder. The first line of that file is a token of 32 hexadecimal digits. The host then writes an empty file `<request without suffix>.<token>.step.<step>` for each start step. The steps are `dotnet`, `mapped`, `log`, `error` and `ended`. The native host writes no `mapped` step, because the TV glibc loads the library.

## More apps in one package

A package can contain more apps through `extraApps`. The manifest lists them before the main app. For a launch of the first UI app of a package, the TV starts the last one, so `nativeApp` adds a hidden first UI app to a package with more than one, see [More apps and files](packaging.md#more-apps-and-files).

## Privilege context

A package can request a privilege context with `context` in `lib.nativeApp`: `owner` (the default), `sdk`, `root` or an exact identity. For another context, the host loads `libtfroot.so`. The library asks the persistent TizenForge Root service to start the app again with that identity. When the root service is not active, the app exits with code 1. The value is not a security boundary, because every app of loader can use this route. The TizenForge Root project describes the root service. [Privilege levels](root/privilege-levels.md) gives the measured identities.

Linux 4.1, the kernel of Tizen 3, has no ambient capabilities. The `root` context works because uid 0 keeps its capabilities across `execve`. A non-root exact context with capabilities cannot keep them across `execve`. The switch then starts the app library directly in the switch child without `execve`, after it verifies the identity and writes the confirmation. This path runs in the single-threaded native host.

## More native libraries and programs

Your Rust code can load more native libraries, for example a C library or a game engine, with `dlopen`. Build them for the 32-bit ARM processor of the TV and add them to the package with `extraFiles`. Your code can also start the programs in the package with `posix_spawn` or `exec`. The sections below give the rules that differ from `ld.so`. The loader sections apply to the Tizen 4 host. On Tizen 3, the TV glibc loads every library directly, so `DT_RUNPATH=$ORIGIN` finds the libraries of the package.

## Tizen 3 libraries

Tizen 3 has glibc 2.20. glibc 2.20 crashes when `BIND_NOW` binds a library with non-adjacent relocations. Libraries that the TV glibc loads must use lazy binding and must have no `BIND_NOW` flag. The Tizen 3 build sets `-Wl,-z,lazy` and `-Wl,-rpath,$ORIGIN` in the linker. The pack step refuses a Tizen 3 library with `BIND_NOW` or without the `$ORIGIN` run path. `tv-glibc-check 2.20` checks that a library needs no function that glibc 2.20 lacks.

## Libraries

- The app has priority: a library in `res/app` replaces the copy of the TV with the same name.
- Do not bring a part of glibc. A process can have only one.
- Bring `libgcc_s.so.1` and `libstdc++.so.6` if the app uses C++ exceptions. The TV copies cannot unwind the libraries of the app, and an exception ends the process.
- List each library that you use in `DT_NEEDED`. The loader does not search other TV libraries, unless glibc has them in its global scope.
- Do not change a library file in place while the app runs. The loader maps the code and the constants from the file.
- The loader maps the code of a library from its file, so the page cache shares the clean code pages between the apps that map the same file. A relocation of the code copies only the page that it changes.
- If the TV refuses the executable mapping of the file, the loader copies the code into anonymous memory. Then each app process holds its own copy of the code. `host.log` has a line for each library that runs from a copy.
- The loader refuses a file in which a segment ends after the end of the file.
- A library for a newer glibc loads if the TV has all its functions. The loader ignores a missing `GLIBC_` version, and `ld.so` does not.
- Build C and C++ libraries with `tv-cc` and `tv-c++` of `lib.toolchain`. `tv-glibc-check` of `lib.glibcCheck` fails when a library needs a glibc function that the TV does not have.

## dlclose

`dlclose` does not run destructors and does not free the memory. If a library stops threads or closes files in a destructor, call its own cleanup function before `dlclose`. The next `dlopen` starts the library again with new global variables.

## Programs

The TV also refuses to run an unsigned program. The loader therefore runs the programs of the app inside the current process, or inside a fork for `posix_spawn`. This has limits:

- `system`, `popen` and a shell cannot run a program of the app.
- A program with its own thread-local variables fails with `ENOEXEC`. This includes each Rust program with `std`. A library with an entry point and without a program interpreter does not have this limit.
- `posix_spawn` returns before the constructors of the program run, so its result does not show an error in them.

After `tizenforge_set_load_all(1)`, the loader runs every ELF program in-process. Then `execvp` and `posix_spawnp` also search `PATH`, and the loader starts the interpreter of a `#!` script. It gives a `sh` or `bash` script to bash as `bash -c '. "$0"' script`, because bash refuses to run an unsigned script file.
