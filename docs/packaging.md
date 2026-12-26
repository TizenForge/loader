# Packaging

## Flake outputs

The flake outputs `libs.<system>`, `packages.<system>`, `checks.<system>`, `devShells.<system>` and `formatter.<system>` for `x86_64-linux` and `aarch64-linux`. The attribute `lib` is an alias for `libs.x86_64-linux`.

## Build commands

The Nix build uses official Rust components and a .NET 6 SDK for the host system. The TV target is 32-bit ARM.

`nix build` makes the package `result/<prefix>.<id>.tpk`, a release build with the profile of `Cargo.toml`. Two more commands use the package:

- `nix build .#default.debug` makes a debug build with the dev profile of cargo. It keeps the debug assertions, and the app runs slower.
- `nix flake check` runs `app.checks`: the debug build, `cargo clippy` for the TV with `-D warnings`, the unit and integration tests, and `rustfmt --check`. The tests run with `qemu-arm` and the glibc of an ARM build, not with the files of the TV. A program that the tests start on the build machine, for example an SSH client, goes into the option `testInputs`.

The build keeps the dependencies in a derivation of their own, keyed on `Cargo.toml` and `Cargo.lock`, so a change of the sources builds only the app crate. A new revision of the platform or of another git dependency builds only the git crates and the app, unless a manifest changes. A git dependency must not name a branch, a tag or a revision. The debug build, clippy and the tests share one build of the dependencies. The build does not see `flake.nix`, `flake.lock`, `README.md`, `AGENTS.md`, `docs` and `.github` in the folder of the app.

While you change code, use the `dev` command. It builds in the `target` folder of the app without LTO, and writes the package into a folder. It prints the path of the package. A change of one file takes some seconds. `tizenforge run . --dev` runs this command with the `loader` and `platform` folders beside the app, and installs and starts the result on the TV.

```sh
nix run .#default.dev -- <folder>
```

The shell of `nix develop` uses the same settings and the same `target` folder:

```sh
nix develop                # shell with the TV toolchain
cargo build --release
cargo test                 # runs the tests with qemu-arm
nix run .#default.pack     # packs the library of cargo into a package
```

A Tizen 4 and newer package contains `bin/tfdotnet`. This is the CoreCLR host that starts `TizenForge.Loader.dll` with the runtime of the TV. The build compiles `tfdotnet` with glibc 2.20, lazy binding and the `$ORIGIN` run path, so one host runs on Tizen 4 and newer. It needs no `corerun`, `/usr/bin/dotnet` or `/usr/bin/dotnet-inhouse`. The flake package `dotnet-host` holds `tfdotnet`. A Tizen 3 package does not contain `tfdotnet`.

## Package one workspace member

For a Cargo workspace, point `nativeApp` at the root containing `Cargo.lock` and select
the library by its Cargo package name. Each TPK can select a different package
from the same workspace.

```nix
loader.lib.nativeApp {
  workspace = ./.;
  package = "sample-service";
  prefix = "org.example";
  id = "service";
  name = "Sample service";
  service = true;
}
```

Declare the members explicitly or with directory globs such as `crates/*`.
`nativeApp` reads the package version and edition, including inherited values, and
uses `[lib].name` when present. Declare the packaged library as a `cdylib`.
For a local build run `cargo build --release -p sample-service --lib` from
the workspace root before packing. Standalone apps keep `crate = ./.;`.

## Options of nativeApp

`nativeApp` takes one attribute set. Only `id` and `name` are always necessary, and an app also needs `prefix` or `packageId`.

### The library

| Option | Default | Meaning |
|---|---|---|
| `crate` | `null` | The folder of a crate with its own `Cargo.lock`. |
| `workspace` | `null` | The root of a Cargo workspace. Use it with `package`. |
| `package` | `null` | The Cargo package of the workspace member to pack. |
| `platform` | `null` | The flake of the TizenForge platform. The build uses its crates in place of their git source in `Cargo.lock`. |
| `prebuilt` | `null` | A library that is already built. The package contains it, and no Rust build runs. |
| `sharedLibrary` | `null` | The path on the TV of a library in another package. The package does not contain a library, and `pack` refuses the app. |
| `version` | the Cargo version | The package version, `x.y.z` with x and y at most 255 and z at most 65535. |
| `tizen3` | `false` | Builds the package for Tizen 3: glibc 2.20, the native host in `bin/libtfhost.so` and `bin/tfhost`, a `capp` manifest with `api-version="3.0"`, lazy binding and the `$ORIGIN` run path. |
| `glibc` | `2.24`, or `2.20` with `tizen3` | The glibc version of the TV. A library then uses only the functions of this version. |
| `env` | `{ }` | Environment variables of the Rust build, for example a value that `option_env!` reads. |
| `testInputs` | `[ ]` | Programs that the tests start on the build machine, for example an SSH client. |

### The package and the main app

| Option | Default | Meaning |
|---|---|---|
| `id` | | The last part of the package ID, and the name of the icon file. |
| `name` | | The label of the app on the TV. |
| `prefix` | `null` | The first part of the package ID, for example `org.example`. |
| `packageId` | `<prefix>.<id>` | The package ID. It has 3 to 127 characters, as Tizen requires. |
| `appId` | `packageId` | The ID of the main app. |
| `icon` | `null` | A PNG file. The package contains it as `shared/res/<id>.png`. |
| `privileges` | `[ ]` | Tizen privileges, for example `internet` for `http://tizen.org/privilege/internet`. A value with `://` stays as it is. |
| `service` | `false` | Makes the main app a service application without a window. |
| `onBoot` | `false` | The TV starts the service at boot. Only for a service. |
| `autoRestart` | `false` | The TV starts the service again when it stops. Only for a service. |
| `nodisplay` | `false` | Hides the app from the app lists of the TV. |
| `taskmanage` | `!nodisplay` | Shows the app in the list of running apps. A service always has `false`. |
| `splashScreen` | `true` | Writes `splash-screen-display` in the manifest. With `false`, the TV shows no launch screen of its own before the first frame of the app. |
| `context` | `owner` | The identity of the app: `owner`, `sdk`, `root`, or an attribute set with `uid`, `gid`, `groups`, `capabilities` and `smack`. [Privilege levels](root/privilege-levels.md) describes the identities. |
| `metadata` | `{ }` | More `<metadata>` keys and values of the main app in the manifest. |

Each app gets `http://samsung.com/tv/metadata/use.network` with the value `false`, so it starts while the network is down. Without the key, the TV shows "No Network Connection" in place of the app. An app that cannot start without the network sets the key to `"true"` in `metadata`.

A service with `onBoot = true` also gets `http://tizenforge.github.io/metadata/on-boot` with the value `true`. The installer of the TV ignores the `on-boot` attribute but keeps metadata, so Startup reads this key to start the service at boot.

### More apps and files

`extraApps` is a list of more apps in the same package. Each app has `appId`, `name` and `library`, the path of its library. It can also have `shared`, `service`, `onBoot`, `autoRestart`, `nodisplay`, `taskmanage`, `splashScreen`, `context` and `metadata`, with the same meanings and defaults as for the main app. With `shared = true`, the package does not add `library`. Then `library` is the name of a library that another app of the package already adds, for example `libtizenforge_firewall_ui.so`, or a path on the TV. The `icon` of an extra app is a file name in `shared/res`, and the package does not add the file. The `context` of an extra app is the text of the manifest, for example `exact:uid=…`, and `nativeApp` does not check it.

A package with more than one UI app also gets the hidden UI app `<package>.first`. The app database of Samsung has one row for each package. For a launch of the first UI app, the TV starts the last UI app of the package, so nothing must start `<package>.first`. The TV puts the UI apps before the services, so a service as the first entry does not help.

`extraFiles` is a list of `{ source, target }`. The package contains each `source`, a file or a folder, at the path `target`, for example `res/app/fonts`.

### Tizen 3 packages

Set `tizen3 = true` for a TV with Tizen 3.0. The package then has glibc 2.20, the native host `bin/libtfhost.so` and the native executable `bin/tfhost` in place of `TizenForge.Loader.dll`, `libtfloader.so` and `bin/tfdotnet`. The manifest has `type="capp"`, `api-version="3.0"`, `<profile name="tv"/>` and `exec="libtfhost.so"`. A service app has `exec="tfhost"`, because Tizen 3 starts its exec file directly, and `libtfhost.so` has entry 0. For a context other than `owner`, the package contains `res/app/libtfroot.so` built for glibc 2.20. The host and the libraries of the package use lazy binding, have no `BIND_NOW` flag and have `DT_RUNPATH=$ORIGIN`. The build checks these properties with `readelf` and checks the glibc symbols with `tv-glibc-check 2.20`. It refuses a prebuilt library that binds now or lacks the run path.

```nix
loader.lib.nativeApp {
  crate = ./.;
  prefix = "org.example";
  id = "hello";
  name = "Hello";
  tizen3 = true;
}
```

The flake packages `libtfroot-tizen3`, `native-host` and `dotnet-host` hold the separate Tizen 3 root library, the Tizen 3 host and the CoreCLR host. The check `tizen3-test` verifies them. The `dev` command of a Tizen 3 package uses the glibc 2.20 toolchain.

### Licenses

Each package contains the folder `res/licenses`. `LICENSE` is the `LICENSE` file of the crate or workspace, or the file in the option `license`. `THIRD-PARTY.txt` has the license texts and notices of the Rust crates that the libraries of the package link, from `cargo metadata`. `rust-std.html` has the notices of the Rust standard library. The package attribute `licenseFolder` is this folder. `README.txt` names the source: the option `repository` (default `https://github.com/TizenForge`) and the option `tag` (default `v<version>`). The option `licenses` is an attribute set of more files for parts that are not Rust crates, for example `{ "OFL.txt" = "${lexend.src}/OFL.txt"; }`. The name is the file name in `res/licenses`, and the value is a file or a folder.
