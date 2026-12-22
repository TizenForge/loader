# The official Rust binaries with the prebuilt standard library of the TV target. nixpkgs has an older Rust.
{
  lib,
  stdenv,
  fetchurl,
  autoPatchelfHook,
  makeRustPlatform,
  zlib,
  tv,
}:
let
  version = "1.100.1";
  host = stdenv.hostPlatform.system;
  hosts = {
    x86_64-linux = {
      triple = "x86_64-unknown-linux-gnu";
      cargo = "sha256-8KgffqLjI46F+ts7n1vAMRHtNoaXoE3TUFZ/btg21jg=";
      rustc = "sha256-6Ojwp52iOnUmrqNPLaWeluqPUeTvXlo4MfcfQeY6SV4=";
      rust-std = "sha256-J8b/jOfWqWjcmMdODCFKkqHnth18KwJxiQQLxkmkvcE=";
      clippy = "sha256-tStemc794SpG+GHDnzNaT8RB5cVr3fH0iEU26/Kab9c=";
      rustfmt = "sha256-Jsltv5JTyb6cNAIz2Ryp44UJUzX9ipeiaYNz4YhiBGE=";
    };
    aarch64-linux = {
      triple = "aarch64-unknown-linux-gnu";
      cargo = "sha256-wZlt8YfeaKO2N6IRQkrReYjHju1IMZkGczMIHziYnuk=";
      rustc = "sha256-HBlcZCcE4p2Qj3hOTfaz/ZC8eS+KyKGyIrHfo2yPnkA=";
      rust-std = "sha256-DTEzSSywY+VAc0WPBdxZ1+wFqUT2lC9HhUtq73S27CY=";
      clippy = "sha256-NqOakjRk0BRE7FC2FwSrvu//LyJq0bCxLjCB9oUqrZw=";
      rustfmt = "sha256-xqZOa3/SVPsaowxk3EHfWD9VozZvQoMbGi0xA3Ae7qQ=";
    };
  };
  componentsFor =
    system:
    let
      source = hosts.${system} or (throw "rustc-cross: no Rust 1.100.1 components for host ${system}");
      component =
        file: hash:
        fetchurl {
          url = "https://static.rust-lang.org/dist/${file}.tar.xz";
          inherit hash;
        };
    in
    [
      (component "cargo-${version}-${source.triple}" source.cargo)
      (component "rustc-${version}-${source.triple}" source.rustc)
      (component "rust-std-${version}-${source.triple}" source.rust-std)
      (component "rust-std-${version}-${tv.rustTarget}" "sha256-q4S5shrtDPSMcpcajKxqCezIGW1EXQyxKazfV9p7ors=")
      (component "clippy-${version}-${source.triple}" source.clippy)
      (component "rustfmt-${version}-${source.triple}" source.rustfmt)
    ];
  components = componentsFor host;
in
stdenv.mkDerivation (finalAttrs: {
  pname = "rustc-cross";
  inherit version;
  srcs = components;
  sourceRoot = ".";
  nativeBuildInputs = [ autoPatchelfHook ];
  buildInputs = [
    zlib
    stdenv.cc.cc.lib
  ];
  dontConfigure = true;
  dontBuild = true;
  dontStrip = true;
  installPhase = ''
    runHook preInstall
    for dir in */; do
      bash "$dir/install.sh" --prefix=$out --disable-ldconfig --without=rust-docs
    done
    rm -f $out/lib/rustlib/{install.log,uninstall.sh,manifest-*,components,rust-installer-version}
    runHook postInstall
  '';
  passthru = {
    targetPlatforms = finalAttrs.meta.platforms;
    badTargetPlatforms = [ ];
    # Every Rust build uses this platform, so no build uses the older Rust of nixpkgs.
    rustPlatform = makeRustPlatform {
      cargo = finalAttrs.finalPackage;
      rustc = finalAttrs.finalPackage;
    };
  };
  meta.platforms = [
    "x86_64-linux"
    "aarch64-linux"
  ];
})
