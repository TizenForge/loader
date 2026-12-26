# What UEP allows

## Executable files

UEP is the check of the TV for executable files. It decides which libraries glibc can load:

| Library | Result |
| --- | --- |
| signed or unsigned, on the read-only system partition (`/usr`, `/etc`) | works, no check |
| with a valid Samsung signature, in `/opt` or `/tmp` | works |
| unsigned file in `/opt`, mapped private (`MAP_PRIVATE`), read then execute | works |
| unsigned file written fresh in `/tmp`, mapped private (`MAP_PRIVATE`), read then execute | works |
| in a read-only image that an app mounts in `/opt` or `/tmp` | refused |

The signature is a trailer after the ELF data, and only Samsung can make it. The certificates of a package do not replace it. UEP accepts a private file-backed executable mapping of an unsigned `/opt` library on this firmware. The libraries `libj2v8.so` and `libconscrypt_jni.so`, both unsigned and in `/opt`, run as file-backed `r-xp` mappings in SmartTube, and a probe `mmap` with `PROT_EXEC` of an installed `/opt` `.so` succeeds in an unprivileged app process. The loader therefore maps the code of a `/opt` library from the file, and the page cache shares the clean code pages between the processes that map the same file.

These results come from an S90C with Tizen 7. The [Nuvio Legacy](https://github.com/iqui27/nuvio-native-legacy) project measured that a TV with Tizen 4.0 refuses `dlopen` of an unsigned file and permits executable anonymous memory. The loader therefore copies the code into anonymous memory when the TV refuses the mapping.

On Tizen 3, UEP accepts unsigned code only from a read-only `vdfs` mount. It refuses code in the writable app folder and on exfat USB drives. The package is installed on the internal vdfs partition. The root mount helper finds every ELF file under `bin/`, `res/app/` and `shared/res/` and bind-mounts each file read-only. A directory bind does not give the exemption. `launchpad-loader` can then load `bin/libtfhost.so`, and the native host can load the app libraries and `libtfroot.so` with the TV glibc. The native host has no anonymous copy fallback. A Tizen 3 app must stay on internal storage and must use the read-only file mounts.

The root supervisor on Tizen 4 and newer copies `bin/tfdotnet`, `libtfloader.so`, `TizenForge.Loader.dll`, `bin/tfdotnet` runtime files and `libtizenforge_root_service.so` to `/opt/etc/tizenforge-root/runtime`. It sets the Smack floor label `_` on the copies and their folders with `chsmack -a _`, so every context can execute the host without a Smack rule. The supervisor creates `/run/tizenforge-root-view` and bind-mounts each file into the view. It remounts each bind mount read-only, on the file in the runtime folder too, and binds the read-only file once more for the slave mount namespaces of Tizen 4 and newer. The supervisor starts `$VIEW/tfdotnet`, and the privilege switch starts the same view host. This gives the unsigned host the UEP exemption on a TV with `CONFIG_SECURITY_SFD_CHECK_STATFS` and on a TV without that check, because `/run` is not under `/opt`, `/tmp`, `/var` or `/home`. The supervisor starts a host without arguments and accepts it when it exits with code 2. If the kernel refuses direct exec of the dynamic `tfdotnet`, the supervisor and the switch start it through `/lib/ld-linux.so.3` or `/lib/ld-linux-armhf.so.3`. The package `bin/tfdotnet` can lose its executable bit at install, so the switch uses the dynamic loader for the package file when it is readable but not executable. If the view host fails the probe, the supervisor and the switch fall back to the package `bin/tfdotnet` directly and through the dynamic loader, `corerun`, `/usr/bin/dotnet-inhouse`, a dynamic loader with `/usr/bin/dotnet`, or `/usr/bin/dotnet` directly. A supervisor lock directory with a live-pid check prevents two boot hook runs from replacing the mounts of the active service.

A fresh unsigned file outside `/opt` behaves the same way. A probe on 2026-12-21 wrote a small code file, mapped it `MAP_PRIVATE` read-only, added `PROT_EXEC` with `mprotect`, and called the code. The call succeeded in `/tmp`, `/run`, `/var` and the app data folder on `/opt`. The result holds in the owner app process (uid 5001) and in the root context (uid 0). The location of the file does not change the result, so the loader uses the file-backed mapping from any path.

A read-only image does not avoid the check. A package manager mount installation (`pkgcmd -w`) failed on the S90C with `Image error [-24]` and installed nothing. An image that an app mounts is refused like any other `/opt` file. Only a Samsung system image that is already on the read-only partition works, because the partition is the exception in the first row.

UEP checks every executable mapping, not only the load of a file. A process maps a `memfd` private and executable (`MAP_PRIVATE` with `PROT_EXEC`, or a later `mprotect`), and the code runs. A process cannot map any `memfd` shared and executable (`MAP_SHARED` with `PROT_EXEC`); the call fails with `EPERM`. Two processes therefore cannot share physical code pages through a `memfd`. They share them through a private mapping of the same file.

UEP also checks scripts. bash refuses an unsigned script file in `/opt` or `/tmp` with "[uep][bash] the file is NOT signed". A command string is not a file, so `sh -c '<commands>'` and `tizenforge exec "<commands>"` run. A loop that must run in the background is one `sh -c` string with `nohup`.
