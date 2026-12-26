<img src="icon.svg" alt="" width="96" height="96">

# TizenForge Loader

Build a native Rust library into a Samsung TV app. Loader supplies the toolchain, the .NET host and the Nix packaging function. You can use the Rust standard library without installing the Tizen SDK or obtaining a Samsung partner account.

- **Building a first app?** Start with a [Platform template](https://github.com/TizenForge/platform#start-a-tv-app) for a window and remote input.
- **Packaging your own library?** Follow the [minimal example](#getting-started) below. It prints a message and exits without opening a window.
- **Installing a finished package?** Use the [TizenForge CLI](https://github.com/TizenForge/tizenforge). It handles installation and removal on the TV.

A normal windowed app needs Developer Mode. Reading logs and enabling startup services require root. The [compatibility notes](https://github.com/TizenForge/tizenforge/blob/main/docs/compatibility.md) distinguish test results from target versions.

## What you get

- `TizenForge.Loader.dll`, the .NET host that Tizen 4 and newer start. It reads the library name from the manifest metadata and starts the library.
- `tfdotnet`, the CoreCLR host in `bin/` that starts `TizenForge.Loader.dll` with the runtime of the TV, for example in the root service and in the privilege switch.
- `libtfloader.so`, a loader that loads ELF libraries as `ld.so` does on Tizen 4 and newer. It maps the code of a library from its file.
- The native host `libtfhost.so` and `tfhost` for Tizen 3, which use the TV glibc 2.20 directly.
- A Rust, C and C++ toolchain for the 32-bit ARM processor of the TV, with glibc 2.24 for Tizen 4 and newer and glibc 2.20 for Tizen 3.
- `lib.nativeApp`, a Nix function that makes an installable `.tpk` package from a Rust crate.

## Getting started

You need a Linux PC (`x86_64` or `aarch64`) with [Nix](https://nixos.org/download/) and flakes, and a TV with Tizen 4.0 or newer. Tizen 7 is the tested version. Tizen 3.0 packages need the option `tizen3 = true`, as [Packaging](docs/packaging.md#tizen-3-packages) describes. The project tested the build on `x86_64-linux`.

Make a Rust library crate. `Cargo.toml`:

```toml
[package]
name = "hello"
version = "0.1.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[profile.release]
panic = "abort"
```

`src/lib.rs`:

```rust
use std::ffi::{c_int, c_void};

#[no_mangle]
pub extern "C" fn tizenforge_app_main(_host: *const c_void) -> c_int {
    eprintln!("Hello from Rust");
    0
}
```

`flake.nix`:

```nix
{
  inputs.loader.url = "git+https://github.com/TizenForge/loader.git";

  outputs =
    { loader, ... }:
    let
      system = "x86_64-linux";
      app = loader.libs.${system}.nativeApp {
        crate = ./.;
        id = "hello";
        name = "Hello";
        prefix = "org.example";
      };
    in
    {
      packages.${system}.default = app;
      checks.${system} = app.checks;
      devShells.${system}.default = loader.devShells.${system}.default;
    };
}
```

Change `system` to `aarch64-linux` on an `aarch64` host.

Build the package:

```sh
nix shell nixpkgs#cargo -c cargo generate-lockfile
printf 'target/\nresult\n' > .gitignore
git init && git add -A
nix build
```

This makes `result/org.example.hello.tpk`, a release build. `nix build .#default.debug` makes a debug build, and `nix flake check` runs the checks of the app. [Build commands](docs/packaging.md#build-commands) describes these commands, the checks and the development shell of `nix develop`.

The package is not signed, and the TV installs only signed packages. `nix run .#default.sign` signs it into the current folder, as [Certificates](docs/signing.md#certificates) describes. [tizenforge](https://github.com/TizenForge/tizenforge) or `tizen install` of Tizen Studio installs it on a TV in Developer Mode. The app writes its text to `host.log` in its data folder and ends.

[Options of nativeApp](docs/packaging.md#options-of-nativeapp) lists all options of `lib.nativeApp`, for example the icon and the privileges. For an app with a window, start from a template in the [TizenForge platform](https://github.com/TizenForge/platform). The README of the template tells how to sign, install and publish the app.

## How it works

The package contains the .NET host `TizenForge.Loader.dll`, which is the same for every app. Tizen starts the host, and the host starts `libtfloader.so`. The CoreCLR host `bin/tfdotnet` starts the same host with the runtime of the TV. The loader then loads your library from the package and calls `tizenforge_app_main`. A package can also contain more apps, request a privilege context, and load more native libraries. [How the loader works](docs/loader.md) describes the steps and the rules that differ from `ld.so`.

## More

- [TizenForge platform](https://github.com/TizenForge/platform): the Rust crates `tizenforge-app` and others for real apps, with a window, OpenGL ES, the remote keys, audio, video and app templates.
- [How the loader works](docs/loader.md): the start of an app, more apps in a package, the privilege context, libraries, `dlclose` and programs.
- [Packaging](docs/packaging.md): the build commands, the flake outputs, a package from a Cargo workspace and the options of `nativeApp`.
- [Package signing](docs/signing.md): certificates.
- [What UEP allows](docs/uep.md): executable checks and scripts.
- [Crash diagnosis](docs/crashes.md): finding the function of a crash.
- [Privilege levels on the TV](docs/root/privilege-levels.md): the contexts and the credentials each one holds.
- [TizenForge Root](https://github.com/TizenForge/root): the root service and the methods that establish root.
- [SDB notes](https://github.com/TizenForge/sdb/tree/main/docs): the wire protocol, appinstall, the Host PC IP, concurrency and the loopback override.

> Most of the code and the documentation in this repository were written with AI tools.

## License

Copyright (C) 2026 TizenForge contributors.

This program is released under the [GNU General Public License v3.0](LICENSE) (GPL-3.0-only).

TizenForge is an independent project. Samsung, Google and The Linux Foundation do not make, approve or support it. Samsung is a trademark of Samsung Electronics Co., Ltd. Tizen is a trademark of The Linux Foundation. Android and Google Play are trademarks of Google LLC. Other names are trademarks of their owners.

The root tools that translate or adapt upstream projects are in the [TizenForge Root](https://github.com/TizenForge/root) repository.

`nix/sign/tizen_sign.py` comes from samsung-tv-tools by invaliddayta, under the MIT license in `nix/sign/LICENSE-tizen-sign`. The certificates in `nix/sign/certificates` are public development certificates: the sample author certificate of vitalets/docker-tizen-webos-sdk and the Tizen Public Distributor Signer of Tizen Studio.
