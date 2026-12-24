{
  lib,
  runCommand,
  qemu-user,
  lld,
  binutils,
  stdenv,
  loader,
  rustc-cross,
  tv,
  abi,
  start,
}:
# Runs the loader of this repo as TizenForge.Loader does, with the glibc of nixpkgs instead of the glibc of the TV.
# UEP is not part of this test.
runCommand "tizenforge-loader-test"
  {
    src = lib.fileset.toSource {
      root = ../crates/tizenforge-loader/tests;
      fileset = ../crates/tizenforge-loader/tests;
    };
    nativeBuildInputs = [
      qemu-user
      stdenv.cc
      rustc-cross
      lld
      binutils
    ];
  }
  ''
    work=$PWD
    app=$work/root/res/app
    tv=$work/tv
    mkdir -p "$app" "$tv" data refused/data $out
    cc() { ${stdenv.cc.targetPrefix}cc -O1 -fPIC -Wno-unused-result "$@"; }
    lib() { out_file=$1; shift; cc -shared -Wl,-soname,"$(basename "$out_file")" "$@" -o "$out_file"; }
    cd $src/fixtures
    fixture() { name=$1; shift; lib $app/lib$name.so $name.c "$@"; }

    lib $app/libmain.so -DABI=${abi} -fvisibility=hidden -Wno-nonnull $src/cases/*.c -pthread

    # The search order of the symbols
    lib $app/libcore_a.so -DNAME="'a'" -DONLY=only_in_a core.c
    lib $app/libcore_b.so -DNAME="'b'" core.c
    lib $app/libcore_g.so -DNAME="'g'" core.c
    fixture global
    fixture dep
    fixture user -L$app -ldep
    fixture default -L$app -ldep
    fixture underlinked
    fixture bad_dep
    fixture bad -L$app -lbad_dep
    fixture clash
    fixture absolute -Wl,--defsym=absolute=0x1234
    readelf --dyn-syms -W $app/libabsolute.so | grep -q ' ABS absolute'
    fixture caller
    echo 'V1 { value; };' > $work/real.map
    fixture real -Wl,--version-script=$work/real.map
    fixture wrap -Wl,--no-as-needed -L$app -lreal

    # The names and the life of a library
    mkdir $app/one $app/two
    lib $app/one/libsame.so -DID=1 same.c
    lib $app/two/libsame.so -DID=2 same.c
    cc -shared -Wl,-soname,libversion.so.1 dep.c -o $app/libversion.so.1.0
    ln -s libversion.so.1.0 $app/libversion.so.1
    lib $app/libversion_user.so next_user.c $app/libversion.so.1
    mkdir $app/more
    lib $app/more/libmore.so dep.c
    fixture state
    lib $app/libstate_kept.so state.c
    cc -shared tail.c -o $app/libno_soname.so
    fixture tail
    lib $app/libhead.so next_user.c -L$app -ltail
    lib $app/libreload_dep.so state.c
    lib $app/libreload.so next_user.c -L$app -lreload_dep
    cp $app/libdep.so $app/libmap_first.so
    cp $app/libdep.so $app/libmap_second.so
    fixture args
    fixture fork -pthread
    fixture negative
    fixture tls
    fixture tls_exit -pthread
    for i in $(seq 0 23); do cp $app/libtls.so $app/libtls_$i.so; done

    # The symbol versions
    echo 'V1 { versioned; };' > $work/v1.map
    echo 'V1 { }; V2 { } V1;' > $work/v2.map
    echo 'V3 { versioned; };' > $work/v3.map
    echo 'DECOY { versioned; };' > $work/decoy.map
    mkdir $work/v1 $work/v3 $work/plain
    lib $work/v1/libversioned.so -DVERSION=1 one_version.c -Wl,--version-script=$work/v1.map
    lib $work/v3/libversioned.so -DVERSION=3 one_version.c -Wl,--version-script=$work/v3.map
    lib $work/plain/libversioned.so -DVERSION=4 one_version.c
    lib $app/libdecoy.so -DVERSION=9 one_version.c -Wl,--version-script=$work/decoy.map
    fixture versioned -Wl,--version-script=$work/v2.map
    needs_version() { lib $app/libneeds_$1.so needs_version.c $2/libversioned.so; }
    needs_version v1 $work/v1
    needs_version v2 $app
    needs_version v3 $work/v3
    needs_version any $work/plain
    cp $app/libneeds_v2.so $app/libneeds_v2_late.so
    cp $app/libneeds_any.so $app/libneeds_any_late.so

    # The libraries of the TV
    lib $tv/libtv_counter.so dep.c
    lib $tv/libtv_path.so dep.c
    lib $tv/libtv_path_user.so next_user.c -L$tv -ltv_path
    cc -shared -Wl,-soname,$tv/libtv_needed_path.so -Dnext=needed_path_next dep.c -o $tv/libtv_needed_path.so
    lib $app/libneeds_path.so -Dnext=needed_path_next next_user.c $tv/libtv_needed_path.so
    readelf -dW $app/libneeds_path.so | grep -qF "[$tv/libtv_needed_path.so]"
    lib $tv/libtv.so tv.c
    fixture needs_tv -L$tv -ltv
    cp $app/libneeds_tv.so $app/libneeds_tv_late.so
    lib $app/libneeds_tv_unlisted.so needs_tv.c
    lib $app/libtv_rival.so -DRESULT="'r'" tv.c
    echo 'V7 { versioned; };' > $work/v7.map
    lib $tv/libtv_versioned.so -DVERSION=7 one_version.c -Wl,--version-script=$work/v7.map
    lib $app/libneeds_v7.so needs_version.c $tv/libtv_versioned.so
    # The copy of the app has priority over the TV, also for a library that glibc already has.
    lib $tv/libboth.so -Dnext=both_next dep.c
    lib $app/libboth.so -Dnext=both_next dep.c
    lib $app/libown_copy.so -Dnext=both_next next_user.c -L$app -lboth
    fixture parent
    fixture closer
    lib $app/libreal_parent.so parent.c
    lib $tv/libremoved.so tv.c
    lib $app/libneeds_absent.so needs_tv.c -L$tv -lremoved
    rm $tv/libremoved.so

    # The file formats and the languages
    fixture relr -fuse-ld=lld -Wl,--pack-dyn-relocs=relr
    readelf -dW $app/librelr.so | grep -q '(RELR)'
    fixture ifunc
    fixture relocations
    for kind in ABS32 IRELATIVE; do readelf -rW $app/librelocations.so | grep -q R_ARM_$kind; done
    lib $app/libsysv.so state.c -Wl,--hash-style=sysv
    lib $app/libgnu.so state.c -Wl,--hash-style=gnu
    lib $app/libthrow.so cxx.cpp -lstdc++
    lib $app/libunique.so cxx.cpp -lstdc++
    cp -L ${lib.getLib stdenv.cc.cc}/${stdenv.hostPlatform.config}/lib/lib{stdc++.so.6,gcc_s.so.1} $app/
    rustc --target ${tv.rustTarget} ${tv.rustFlags} --edition 2021 --crate-type cdylib -O \
      -C linker=${stdenv.cc.targetPrefix}cc -D warnings -o $app/libstd.so std.rs

    # The programs
    cc child.c -o $app/child
    cc -no-pie child.c -o $app/child_exec
    readelf -h $app/child_exec | grep -q 'EXEC (Executable file)'
    fixture ending
    cc ending_child.c -o $app/ending_child -L$app -lending
    cc -DTHREAD_LOCAL child.c -o $app/child_tls
    readelf -lW $app/child_tls | grep -q ' TLS '
    cc -DTHREAD_LOCAL -ftls-model=local-exec child.c -o $app/child_tls_static
    readelf -lW $app/child_tls_static | grep -q ' TLS '
    cc child_tls_literal.c -o $app/child_tls_literal
    readelf -lW $app/child_tls_literal | grep -q ' TLS '
    cc child_tls_loop.c -o $app/child_tls_loop
    readelf -lW $app/child_tls_loop | grep -q ' TLS '
    cc -shared -DTHREAD_LOCAL child.c -o $app/libchild_tls.so -l:Scrt1.o -Wl,-e,_start
    head -c 2000 $app/child > $app/broken

    cd $work
    # The loader takes _Unwind_Resume from the process, which has libgcc_s on the TV because of .NET.
    cc -DSTART=${start} $src/host.c -o host -rdynamic -Wl,--no-as-needed -lgcc_s

    # A TV that refuses the executable mapping of an unsigned file. It runs next to the normal test.
    cp -r root refused/root
    timeout 300 qemu-arm -E UEP=1 -E LD_LIBRARY_PATH=$tv -E TV=$tv ./host ${loader}/libtfloader.so $PWD/refused/root $PWD/refused/data libmain.so > refused/result 2>&1 &
    refused=$!

    status=0
    timeout 300 qemu-arm -E LD_LIBRARY_PATH=$tv -E TV=$tv ./host ${loader}/libtfloader.so $PWD/root $PWD/data libmain.so 2>&1 | tee $out/result || status=$?
    echo "exit status $status"
    cp data/host.log $out/
    if [ $status != 0 ] || ! grep -qx '0 failures' $out/result; then
      cat data/host.log
      exit 1
    fi
    if ! wait $refused || ! grep -qx '0 failures' refused/result || ! grep -q 'libmain.so runs from a copy' refused/data/host.log; then
      cat refused/result refused/data/host.log
      echo 'the run with refused file mappings failed'
      exit 1
    fi
    if grep 'dlsym ' data/host.log; then echo 'a failed dlsym is in host.log'; exit 1; fi
    grep -qE 'elf: 0x[0-9a-f]{8}-0x[0-9a-f]{8} libthrow\.so$' data/host.log

    run() {
      status=0
      folder=$1; shift
      mkdir -p "$folder"
      qemu-arm "$@" ./host ${loader}/libtfloader.so $PWD/root "$folder" $library || status=$?
      cat "$folder/host.log"
    }
    has() { grep -qE "$1" "$folder/host.log" || { echo "host.log has no line $1"; exit 1; }; }
    ends() { [ $status = $1 ] || { echo "the exit status is $status, not $1"; exit 1; }; }

    library=libnegative.so
    mkdir -p usb/USBDriveA1/tizenforge-logs
    export USB=$PWD/usb
    run $PWD/negative
    ends 253
    has '^text on stderr$'
    for i in $(seq 100); do grep -q '^text on stderr$' usb/USBDriveA1/tizenforge-logs/root.log && break; sleep 0.1; done
    cmp "$folder/host.log" <(sed '/^==> /d; /^$/d' usb/USBDriveA1/tizenforge-logs/root.log)
    unset USB
    run $PWD/other_start -E START=0
    ends 1
    has 'TizenForge.Loader has interface 0, the loader has ${start}$'
  ''
