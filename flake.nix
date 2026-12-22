{
  description = "TizenForge Loader: turn a native Rust library into an installable Tizen app package";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      outputsFor =
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          lib = pkgs.lib;
          # Build time only, because SDK 6 is out of support.
          inherit
            (import nixpkgs {
              inherit system;
              config.permittedInsecurePackages = [ "dotnet-sdk-6.0.428" ];
            })
            dotnet-sdk_6
            ;
          tv = rec {
            rustTarget = "armv5te-unknown-linux-gnueabi";
            cpu = "cortex-a15";
            rustFlags = "-C target-cpu=${cpu} -C target-feature=-soft-float -C link-arg=-Wl,--hash-style=both";
            glibc = "2.24";
            cargoEnv = builtins.replaceStrings [ "-" ] [ "_" ] (pkgs.lib.toUpper rustTarget);
            cargoEnvLower = builtins.replaceStrings [ "-" ] [ "_" ] rustTarget;
          };
          api = builtins.readFile ./crates/tizenforge-loader/src/api.rs;
          # The version of the Host struct that the loader and the payload libraries share.
          abi = pkgs.lib.head (builtins.match ".*\npub const ABI: u32 = ([0-9]+);.*" api);
          # The version of the arguments that TizenForge.Loader gives to the loader.
          start = pkgs.lib.head (builtins.match ".*\npub const START: u32 = ([0-9]+);.*" api);
          cross = pkgs.pkgsCross.armv5tel-multiplatform;
          crateNames = builtins.attrNames (
            pkgs.lib.filterAttrs (
              name: type: type == "directory" && builtins.pathExists (./crates + "/${name}/Cargo.toml")
            ) (builtins.readDir ./crates)
          );
          capabilityNames = builtins.filter (name: name != null) (
            map (
              line:
              let
                match = builtins.match "    \\(\"(cap_[a-z_]+)\", [0-9]+\\),.*" line;
              in
              if match == null then null else builtins.head match
            ) (pkgs.lib.splitString "\n" (builtins.readFile ./crates/tizenforge-root/src/context.rs))
          );
          cargoDeps = rustc-cross.rustPlatform.importCargoLock { lockFile = ./Cargo.lock; };
          # The dependencies build from the manifests only, so a change of the sources keeps them.
          stubs = pkgs.runCommand "tizenforge-loader-stubs" { } (
            ''
              mkdir -p $out
              cp ${./Cargo.toml} $out/Cargo.toml
              cp ${./Cargo.lock} $out/Cargo.lock
            ''
            + pkgs.lib.concatMapStrings (name: ''
              mkdir -p $out/crates/${name}/src
              cp ${./crates + "/${name}/Cargo.toml"} $out/crates/${name}/Cargo.toml
              touch $out/crates/${name}/src/lib.rs
            '') crateNames
          );
          # The setup hook copies the vendored crates with new times, and cargo then runs their build scripts again.
          keepVendorTimes = ''
            find $cargoDepsCopy -exec touch -h -d @1 {} +
          '';
          sources = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              ./Cargo.toml
              ./Cargo.lock
              ./rustfmt.toml
              ./crates
            ];
          };
          withDependencies =
            name: attrs:
            let
              common = attrs // {
                cargoDeps = cargoDeps;
                sourceRoot = "source";
                nativeBuildInputs = attrs.nativeBuildInputs ++ [ pkgs.zstd ];
              };
              dependencies = pkgs.stdenv.mkDerivation (
                common
                // {
                  name = "tizenforge-loader-${name}-dependencies";
                  src = stubs;
                  unpackPhase = "cp -r --no-preserve=mode ${stubs} source\nrunHook postUnpack";
                  prePatch = keepVendorTimes;
                  installPhase = ''
                    mkdir -p $out
                    tar -c target | zstd -T0 -o $out/target.tar.zst
                  '';
                }
              );
            in
            pkgs.stdenv.mkDerivation (
              common
              // {
                name = "tizenforge-loader-${name}";
                src = sources;
                unpackPhase = "cp -r --no-preserve=mode ${sources} source\nrunHook postUnpack";
                prePatch = keepVendorTimes + ''
                  zstd -d < ${dependencies}/target.tar.zst | tar -x
                '';
                installPhase = attrs.finalInstall;
                buildPhase = attrs.finalBuild;
              }
            );
          cargoCross = ''
            export CARGO_TARGET_${tv.cargoEnv}_LINKER=${toolchain.linker}
            export CARGO_TARGET_${tv.cargoEnv}_RUSTFLAGS="${tv.rustFlags}"
          '';
          rootNative = withDependencies "root-payload" {
            nativeBuildInputs = [
              rustc-cross
              rustc-cross.rustPlatform.cargoSetupHook
            ];
            buildPhase = ''
              ${cargoCross}
              cargo build --offline --locked --release --target ${tv.rustTarget} \
                -p tizenforge-root-agent -p tizenforge-root-archive -p tizenforge-root-session
            '';
            finalBuild = ''
              ${cargoCross}
              cargo build --offline --locked --release --target ${tv.rustTarget} \
                -p tizenforge-root-agent -p tizenforge-root-archive -p tizenforge-root-session
            '';
            finalInstall = ''
              install -Dm444 target/${tv.rustTarget}/release/libtizenforge_root_agent.so $out/libtizenforge_root_agent.so
              install -Dm444 target/${tv.rustTarget}/release/libtizenforge_root_archive.so $out/libtizenforge_root_archive.so
              install -Dm444 target/${tv.rustTarget}/release/libtizenforge_root_session.so $out/libtizenforge_root_session.so
            '';
          };
          rustc-cross = pkgs.callPackage ./nix/toolchain/rust.nix { inherit tv; };
          dotnetProject = pkgs.callPackage ./nix/dotnet.nix { inherit dotnet-sdk_6; };
          toolchain = pkgs.callPackage ./nix/toolchain/zig.nix { inherit tv; };
          glibcCheck = pkgs.callPackage ./nix/toolchain/glibc-check.nix { inherit (cross) glibc; };
          toolchain-test = pkgs.callPackage ./nix/toolchain/test.nix { inherit toolchain glibcCheck; };
          netstandard = pkgs.callPackage ./nix/netstandard.nix { };
          host = pkgs.callPackage ./nix/host.nix { inherit dotnetProject netstandard; };
          loader = pkgs.callPackage ./nix/loader.nix { inherit rustc-cross toolchain tv; };
          sign = pkgs.callPackage ./nix/sign { };
          host-test = pkgs.callPackage ./nix/host-test.nix { inherit dotnetProject loader start; };
          loader-test = cross.callPackage ./nix/loader-test.nix {
            inherit
              loader
              rustc-cross
              tv
              abi
              start
              ;
            inherit (pkgs)
              runCommand
              qemu-user
              lld
              binutils
              ;
          };
          rootPayload = pkgs.runCommand "tizenforge-root-payload" { passthru.metadata = rootMetadata; } ''
            mkdir -p $out
            install -Dm444 ${host}/TizenForge.Loader.dll $out/TizenForge.Loader.dll
            install -Dm444 ${loader}/libtfloader.so $out/libtfloader.so
            install -Dm444 ${rootNative}/libtizenforge_root_archive.so $out/libtizenforge_root_archive.so
            install -Dm444 ${rootNative}/libtizenforge_root_agent.so $out/libtizenforge_root_agent.so
            install -Dm444 ${rootNative}/libtizenforge_root_session.so $out/libtizenforge_root_session.so
          '';
          tfroot = withDependencies "tfroot" {
            TIZENFORGE_ROOT_PAYLOAD_DIR = "${rootPayload}";
            nativeBuildInputs = [
              rustc-cross
              rustc-cross.rustPlatform.cargoSetupHook
            ];
            buildPhase = ''
              ${cargoCross}
              cargo build --offline --locked --release --target ${tv.rustTarget} -p tizenforge-root
            '';
            finalBuild = ''
              ${cargoCross}
              cargo build --offline --locked --release --target ${tv.rustTarget} -p tizenforge-root
            '';
            finalInstall = ''
              install -Dm444 target/${tv.rustTarget}/release/libtizenforge_root.so $out/lib/libtfroot.so
            '';
          };
          # The dependency graph of libtfroot for the third-party license file of each package.
          rootMetadata = pkgs.stdenv.mkDerivation {
            name = "tizenforge-root-metadata";
            src = stubs;
            inherit cargoDeps;
            nativeBuildInputs = [
              rustc-cross.rustPlatform.cargoSetupHook
              rustc-cross
              pkgs.python3
            ];
            buildPhase = "cargo metadata --offline --format-version 1 --filter-platform ${tv.rustTarget} > metadata.json";
            installPhase = "python3 ${./nix/licenses/third-party.py} collect metadata.json $out";
          };
          nativeApp = pkgs.callPackage ./nix/native-app.nix {
            signer = sign;
            inherit
              testRoot
              rustc-cross
              host
              loader
              toolchain
              tv
              ;
            capabilities = capabilityNames;
            rootLibrary = tfroot;
            inherit rootMetadata;
          };
          # The glibc and libgcc_s of an ARM build, so that qemu-arm runs the tests of an app.
          testRoot = pkgs.runCommand "tizenforge-test-root" { } ''
            mkdir -p $out/lib
            ln -s ${cross.glibc}/lib/* ${cross.stdenv.cc.cc.lib}/${cross.stdenv.hostPlatform.config}/lib/* $out/lib/
          '';
          devShell = pkgs.callPackage ./nix/dev-shell.nix {
            inherit (pkgs) qemu-user;
            inherit
              testRoot
              rustc-cross
              sign
              toolchain
              tv
              rootPayload
              ;
          };
          container = pkgs.callPackage ./nix/container.nix {
            inherit
              devShell
              host
              loader
              netstandard
              dotnet-sdk_6
              ;
            version = self.shortRev or "dirty";
          };
          native-app-test = pkgs.callPackage ./nix/native-app-test.nix {
            inherit nativeApp loader;
          };
        in
        {
          libs.${system} = {
            inherit
              nativeApp
              dotnetProject
              netstandard
              toolchain
              glibcCheck
              tv
              ;
            abi = pkgs.lib.toInt abi;
          };
          packages.${system} = {
            inherit
              host
              sign
              loader
              rustc-cross
              container
              toolchain
              glibcCheck
              ;
            root-payload = rootPayload;
            libtfroot = tfroot;
          };
          checks.${system} = {
            inherit
              host
              host-test
              loader
              loader-test
              native-app-test
              toolchain-test
              ;
            tests = withDependencies "tests" {
              TIZENFORGE_ROOT_PAYLOAD_DIR = "${rootPayload}";
              nativeBuildInputs = [
                pkgs.bash
                rustc-cross
                rustc-cross.rustPlatform.cargoSetupHook
                pkgs.util-linux
              ];
              buildPhase = "cargo test --offline --locked --workspace --all-features --no-run";
              finalBuild = "set -o pipefail; cargo test --offline --locked --workspace --all-features 2>&1 | tee $TMPDIR/tests";
              finalInstall = "cp $TMPDIR/tests $out";
            };
            clippy =
              let
                clippy = flags: ''
                  export CARGO_TARGET_${tv.cargoEnv}_RUSTFLAGS="${tv.rustFlags}"
                  cargo clippy --offline --locked --workspace --target ${tv.rustTarget} --all-features --all-targets ${flags}
                '';
              in
              withDependencies "clippy" {
                TIZENFORGE_ROOT_PAYLOAD_DIR = "${rootPayload}";
                nativeBuildInputs = [
                  rustc-cross
                  rustc-cross.rustPlatform.cargoSetupHook
                ];
                buildPhase = clippy "";
                finalBuild = clippy "-- -D warnings";
                finalInstall = "touch $out";
              };
            format = pkgs.runCommand "tizenforge-loader-format" { nativeBuildInputs = [ rustc-cross ]; } ''
              cd ${sources}
              find crates -name '*.rs' -not -path '*/target/*' | xargs rustfmt --check --edition 2024
              touch $out
            '';
          };
          devShells.${system}.default = devShell;
          formatter.${system} = pkgs.nixfmt;
        };
      perSystem = map outputsFor systems;
      merged = nixpkgs.lib.foldl' nixpkgs.lib.recursiveUpdate { } perSystem;
      primary = outputsFor "x86_64-linux";
    in
    merged // { lib = primary.libs.x86_64-linux; };
}
