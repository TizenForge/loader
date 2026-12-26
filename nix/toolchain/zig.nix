# The zig toolchain of the TV for one glibc version: tv-cc, tv-c++, tv-ar and tv-ranlib for C and C++, and the linker that rustc calls.
# zig gives the headers and the link stubs of the glibc version, so a library needs only the functions that this glibc has.
{
  lib,
  writeShellScript,
  writeShellScriptBin,
  symlinkJoin,
  zig,
  libglvnd,
  tv,
  glibcVersion ? tv.glibc,
}:
let
  target = "-target arm-linux-gnueabi.${glibcVersion}";
  # glibc 2.20 crashes on BIND_NOW with non-adjacent relocations, so Tizen 3 keeps lazy binding.
  # The $ORIGIN run path finds the libraries of the package next to the binary.
  tizen3LinkFlags = lib.optionalString (glibcVersion == "2.20") " -Wl,-z,lazy -Wl,-rpath,'$ORIGIN'";
  cache = "export ZIG_GLOBAL_CACHE_DIR=\${ZIG_GLOBAL_CACHE_DIR:-\${TMPDIR:-/tmp}/zig-cache}";
  # softfp keeps the soft-float calling convention of the TV and uses VFPv4 and NEON. Zig turns vfp2 off, which breaks NEON code.
  # The Khronos EGL and GLES headers come last, for libraries that render with GLES.
  flags = "${target} -mcpu=${
    lib.replaceStrings [ "-" ] [ "_" ] tv.cpu
  } -mfloat-abi=softfp -Xclang -target-feature -Xclang +vfp2 -fPIC -ftls-model=global-dynamic -idirafter ${lib.getDev libglvnd}/include";
  compiler =
    name: mode:
    writeShellScriptBin name ''
      ${cache}
      mode=${mode}
      args=()
      for arg in "$@"; do
        case "$arg" in
          -Wl,-no-undefined | -Wl,--no-undefined) args+=(-Wl,-z,defs) ;;
          -Wl,--gc-sections,* | --target=* | -march=* | -mfpu=* | -mfloat-abi=* | -mtune=* | -mcpu=* | -flto | -flto=*) ;;
          *) args+=("$arg") ;;
        esac
      done
      # C++ code often links with $(CC); the C++ driver adds libc++ only when an object needs it.
      case " $* " in
        *" -c "* | *" -E "* | *" -S "* | *" -M "* | *" -MM "*) ;;
        # Hand-written ARM assembler keeps absolute addresses in .text; the loader relocates before mprotect.
        *)
          mode=c++
          args+=(-Wl,-z,notext${tizen3LinkFlags})
          ;;
      esac
      source=""
      previous=""
      for arg in "''${args[@]}"; do
        [ "$previous" != -o ] && case "$arg" in *.S | *.s) source=$arg ;; esac
        previous=$arg
      done
      if [ -n "$source" ] && [ "$mode" = cc ]; then
        # The clang assembler finds .endm only at a line start, but cpp joins #define macros into one line.
        defines=()
        skip=0
        for arg in "''${args[@]}"; do
          if [ $skip = 1 ]; then skip=0; continue; fi
          case "$arg" in
            -o) skip=1 ;;
            -o* | -c | "$source" | -M* ) ;;
            *) defines+=("$arg") ;;
          esac
        done
        unified=$(mktemp --suffix=.s)
        # The -Xclang vfp2 feature does not reach the assembler, so the file declares its FPU itself.
        echo .fpu neon-vfpv4 > "$unified"
        case "$source" in
          *.s) cat "$source" >> "$unified" ;;
          *) ${lib.getExe zig} cc ${flags} "''${defines[@]}" -E -x assembler-with-cpp "$source" | sed '/\.macro\|\.endm/ s/;/\n/g' >> "$unified" || exit 1 ;;
        esac
        for i in "''${!args[@]}"; do
          [ "''${args[$i]}" = "$source" ] && args[$i]=$unified
        done
        ${lib.getExe zig} cc ${flags} "''${args[@]}" -Wno-date-time
        status=$?
        rm -f "$unified"
        exit $status
      fi
      exec ${lib.getExe zig} $mode ${flags} "''${args[@]}" -Wno-date-time
    '';
  tool =
    name: command:
    writeShellScriptBin name ''
      ${cache}
      exec ${lib.getExe zig} ${command} "$@"
    '';
in
symlinkJoin {
  name = "tv-toolchain-glibc-${glibcVersion}";
  paths = [
    (compiler "tv-cc" "cc")
    (compiler "tv-c++" "c++")
    (tool "tv-ar" "ar")
    (tool "tv-ranlib" "ranlib")
    (tool "host-cc" "cc")
    (tool "host-c++" "c++")
  ];
  passthru = {
    inherit glibcVersion;
    unifyAsm = ./unify-asm.py;
    # rustc passes its own flags, so the linker gives zig only the target.
    linker = writeShellScript "tv-linker" ''
      ${cache}
      exec ${lib.getExe zig} cc ${target} "$@"${tizen3LinkFlags}
    '';
  };
}
