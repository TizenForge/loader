loader is the base of the other repositories. It has the .NET host, the ELF loader, the TV toolchain, `lib.nativeApp` and the root switch library. `platform`, the apps and `tizenforge` use it. [README.md](README.md) describes the build and links to the pages in `docs/`.

Run `nix flake check` after a change. The tests run on the PC, so also try a change of the loader or the host on a TV. Add a case to `tests/` when the loader behaves differently.

Some code has two sides that must change together:

- The interface of the loader: `dotnet/Loader.cs`, `crates/tizenforge-loader` and `crates/tizenforge-root/src/host.rs`. A new value of `ABI` also needs the same value in `platform`. Change `START` only with the arguments of `tizenforge_start`, because installed apps keep their `TizenForge.Loader.dll`.
- The root service protocol: `crates/tizenforge-root/src/service.rs` copies the client part of `crates/tizenforge-root-core/src/service.rs` in the root repository. The root service and the other root protocols are in the root repository.

To test a change in an app without a push, run Nix in the app with this checkout:

```sh
cd ../retro
nix build --override-input loader ../loader
```
