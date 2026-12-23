{
  lib,
  stdenvNoCC,
  rustc-cross,
  toolchain,
  binutils,
  gawk,
  tv,
}:
# TizenForge.Loader only copies the segments and calls the ELF entry tizenforge_start, which relocates the loader itself
# with the relocation types of crates/tizenforge-loader/src/relocate.rs. Nothing sets up TLS or runs constructors for the loader.
stdenvNoCC.mkDerivation {
  pname = "tizenforge-loader";
  version = "0.2.0";
  src = lib.fileset.toSource {
    root = ../crates/tizenforge-loader;
    fileset = ../crates/tizenforge-loader/src;
  };
  nativeBuildInputs = [
    rustc-cross
    binutils
    gawk
  ];
  buildPhase = ''
    runHook preBuild
    # Edition 2024 rejects the unsafe calls in the loader's unsafe functions.
    rustc \
      --target ${tv.rustTarget} \
      ${tv.rustFlags} \
      --edition 2021 \
      --crate-type cdylib \
      --crate-name tfloader \
      -C opt-level=3 \
      -C panic=abort \
      -C force-unwind-tables=no \
      -C relocation-model=pic \
      -C lto=fat \
      -C codegen-units=1 \
      -C linker=${toolchain.linker} \
      -C link-arg=-Wl,--gc-sections \
      -C link-arg=-nostartfiles \
      -C link-arg=-Wl,-e,tizenforge_start \
      -C strip=debuginfo \
      -D warnings \
      -o libtfloader.so \
      src/lib.rs
    runHook postBuild
  '';
  doCheck = true;
  checkPhase = ''
    runHook preCheck
    # A negated command or a list does not stop the build with set -e, so each check exits itself.
    fail() { echo "libtfloader.so: $1" >&2; exit 1; }
    readelf -h libtfloader.so | grep -q 'soft-float ABI' || fail "not soft-float"
    if readelf -lW libtfloader.so | grep -q TLS; then fail "TLS"; fi
    kinds=$(readelf -rW libtfloader.so | awk '/R_ARM/ { print $3 }' | sort -u | grep -vxE 'R_ARM_(NONE|ABS32|GLOB_DAT|JUMP_SLOT|RELATIVE)' || true)
    [ -z "$kinds" ] || fail "relocation types that boot.rs does not apply: $kinds"
    if readelf -dW libtfloader.so | grep -qE '\((TEXTREL|INIT|INIT_ARRAY|PREINIT_ARRAY)\)'; then fail "text relocations or constructors"; fi
    first=$(readelf -lW libtfloader.so | awk '$1 == "LOAD" { print $2, $3; exit }')
    [ "$first" = "0x000000 0x00000000" ] || fail "the first segment does not map the ELF header at 0"
    entry=$(readelf -hW libtfloader.so | awk '/Entry point/ { print strtonum($4) }')
    start=$(readelf --dyn-syms -W libtfloader.so | awk '$8 == "tizenforge_start" { print strtonum("0x" $2) }')
    [ -n "$start" ] && [ "$entry" = "$start" ] || fail "the ELF entry is not tizenforge_start"
    # The bootstrap resolves the imports with dlsym, and only glibc is sure to be in the process.
    imports=$(readelf --dyn-syms -W libtfloader.so | awk '$7 == "UND" && $8 != "" { print $8 }' | grep -vE '@GLIBC_|^_Unwind_Resume$' || true)
    [ -z "$imports" ] || fail "imports outside glibc: $imports"
    runHook postCheck
  '';
  installPhase = ''
    runHook preInstall
    install -Dm444 libtfloader.so $out/libtfloader.so
    runHook postInstall
  '';
}
