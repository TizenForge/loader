# cargo builds for the TV in this shell, as lib.nativeApp does, but incrementally and without LTO, so a change builds in seconds.
{
  mkShell,
  binutils,
  rustc-cross,
  toolchain,
  sign,
  tv,
  qemu-user,
  testRoot,
}:
mkShell (
  import ./dev-environment.nix {
    inherit
      toolchain
      tv
      qemu-user
      testRoot
      ;
  }
  // {
    packages = [
      rustc-cross
      binutils
      toolchain
      sign
    ];
    shellHook = ''
      # nix develop gives each shell a new TMPDIR and can leave it behind, so a cache there fills /tmp.
      export ZIG_GLOBAL_CACHE_DIR="''${ZIG_GLOBAL_CACHE_DIR:-''${XDG_CACHE_HOME:-$HOME/.cache}/zig}"
    '';
  }
)
