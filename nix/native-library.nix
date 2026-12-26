# Builds the Rust library of an app with the soft-float ABI of the TV.
{
  lib,
  stdenv,
  runCommand,
  zstd,
  python3,
  rustc-cross,
  binutils,
  qemu-user,
  toolchain,
  testRoot,
  tv,
  glibcCheck ? null,
}:
{
  pname,
  version,
  crate,
  members,
  package,
  library,
  platform,
  loaderSource ? null,
  glibc,
  mode ? "release",
  env ? { },
  testInputs ? [ ],
  tizen3 ? false,
}:
let
  inherit (rustc-cross) rustPlatform;
  # release builds the library as Cargo.toml says, debug builds it with the dev profile, clippy only checks it, and test
  # runs its unit and integration tests with qemu-arm.
  output = "target/${tv.rustTarget}/${if mode == "release" then "release" else "debug"}";
  profileFlag = lib.optionalString (mode == "release") "--release";
  # The debug build, clippy and the tests use the dev profile, so one build of the dependencies serves them.
  dependencyName = if mode == "release" then pname else "${lib.removeSuffix "-${mode}" pname}-dev";
  dependencyCommands =
    if mode == "release" then
      [ "build" ]
    else
      [
        "test --no-run"
        "clippy"
      ];
  compilers = toolchain.override { glibcVersion = glibc; };
  selectPackage = lib.optionalString (package != null) "--package ${lib.escapeShellArg package}";
  platformCrates =
    if platform == null then { } else import ./cargo-members.nix { inherit lib; } platform;
  platformFolders = lib.unique (lib.attrValues platformCrates);
  appManifests =
    [ (crate + "/Cargo.toml") ]
    ++ map (folder: crate + "/${folder}/Cargo.toml") (lib.remove "." (lib.attrValues members));
  loaderTree =
    if loaderSource != null && lib.any (path: lib.hasInfix "TizenForge/loader" (builtins.readFile path)) appManifests then
      loaderSource
    else
      null;
  loaderCrates =
    if loaderTree == null then { } else import ./cargo-members.nix { inherit lib; } loaderTree;
  loaderFolders = lib.unique (lib.attrValues loaderCrates);
  pathCrateNames = lib.attrNames platformCrates ++ lib.attrNames loaderCrates;
  usePathSources = platform != null || loaderTree != null;
  without =
    names: src:
    lib.cleanSourceWith {
      inherit src;
      name = "source";
      filter = path: _: !lib.elem (lib.removePrefix "${toString (src.origSrc or src)}/" path) names;
    };
  # The build does not read these files, so a change of them keeps the build of the app.
  platformSource = without [
    ".github"
    "AGENTS.md"
    "README.md"
    "docs"
    "flake.lock"
    "flake.nix"
    "templates"
    "tests"
  ] platform;
  # With a platform, the build writes its own Cargo.lock.
  crateSource = without (
    [
      ".github"
      "AGENTS.md"
      "README.md"
      "docs"
      "flake.lock"
      "flake.nix"
    ]
    ++ lib.optional usePathSources "Cargo.lock"
  ) crate;
  # Cargo.lock gives the platform and loader crates a git source, and the build uses the flake inputs in their place.
  withoutGitSource =
    text:
    let
      entries = lib.splitString "\n\n" text;
      isPlatform =
        entry: lib.any (name: lib.hasInfix "\nname = \"${name}\"\n" entry) pathCrateNames;
      strip =
        entry:
        lib.concatStringsSep "\n" (
          lib.filter (line: !lib.hasPrefix "source = \"git+" line) (lib.splitString "\n" entry)
        );
    in
    lib.concatMapStringsSep "\n\n" (entry: if isPlatform entry then strip entry else entry) entries;
  lockFile =
    if !usePathSources then
      crate + "/Cargo.lock"
    else
      builtins.toFile "Cargo.lock" (withoutGitSource (builtins.readFile (crate + "/Cargo.lock")));
  # The other git crates, such as the client of the System service. Each entry of gitSources is one checkout.
  gitPackages = lib.filter (
    package: lib.hasPrefix "git+" (package.source or "")
  ) (lib.importTOML lockFile).package;
  gitSources = lib.imap0 (
    index: source:
    let
      parts = builtins.match "git\\+([^?#]+)#(.*)" source;
      # The arguments of importCargoLock, so Nix fetches the source one time.
      checkout = builtins.fetchGit {
        url = lib.head parts;
        rev = lib.last parts;
        allRefs = true;
        submodules = true;
      };
      folders = import ./cargo-members.nix { inherit lib; } checkout;
    in
    assert lib.assertMsg (
      parts != null
    ) "nativeApp: the git dependency ${source} must not name a branch, a tag or a revision";
    {
      inherit checkout;
      url = lib.head parts;
      folder = "git/${toString index}";
      crates = lib.genAttrs (map (package: package.name) (
        lib.filter (package: package.source == source) gitPackages
      )) (name: folders.${name});
    }
  ) (lib.unique (map (package: package.source) gitPackages));
  # The lock of the dependency build does not name the revisions of the git crates.
  stubLockFile = builtins.toFile "Cargo.lock" (
    lib.concatStringsSep "\n" (
      lib.filter (line: !lib.hasPrefix "source = \"git+" line) (
        lib.splitString "\n" (builtins.readFile lockFile)
      )
    )
  );
  # The dependencies build from the manifests only, so a change of the app, the platform or a git crate keeps them.
  manifest = name: path: builtins.path { inherit path name; };
  hasBuildScript = path: builtins.pathExists (path + "/build.rs");
  # cargo refuses a manifest that names a target file that does not exist.
  targetFiles =
    path:
    let
      toml = lib.importTOML (path + "/Cargo.toml");
      folders = {
        test = "tests";
        example = "examples";
        bench = "benches";
        bin = "src/bin";
      };
    in
    lib.concatLists (
      lib.mapAttrsToList (
        kind: folder: map (target: target.path or "${folder}/${target.name}.rs") (toml.${kind} or [ ])
      ) folders
    );
  touchTargets =
    path: root:
    lib.concatMapStrings (file: ''
      mkdir -p "$(dirname ${root}/${file})"
      touch ${root}/${file}
    '') (targetFiles path);
  stubMember =
    folder:
    let
      source = crate + "/${folder}";
      toml = lib.importTOML (source + "/Cargo.toml");
      target = "$out/${folder}";
      stub = file: ''
        mkdir -p "$(dirname ${target}/${file})"
        touch ${target}/${file}
      '';
      build = toml.package.build or (hasBuildScript source);
      script = if builtins.isString build then build else "build.rs";
    in
    ''
      mkdir -p ${target}
      cp ${manifest "Cargo.toml" (source + "/Cargo.toml")} ${target}/Cargo.toml
      ${lib.optionalString (toml ? lib || builtins.pathExists (source + "/src/lib.rs")) (
        stub (toml.lib.path or "src/lib.rs")
      )}
      ${lib.optionalString (builtins.pathExists (source + "/src/main.rs")) (stub "src/main.rs")}
      ${touchTargets source target}
      ${lib.optionalString (build != false) ''
        mkdir -p "$(dirname ${target}/${script})"
        echo 'fn main() {}' > ${target}/${script}
      ''}
    '';
  stubLibrary =
    source: stub:
    let
      toml = lib.importTOML (source + "/Cargo.toml");
      file = toml.lib.path or "src/lib.rs";
    in
    ''
      mkdir -p "$(dirname ${stub}/${file})"
      cp --no-preserve=mode ${manifest "Cargo.toml" (source + "/Cargo.toml")} ${stub}/Cargo.toml
      touch ${stub}/${file}
      ${touchTargets source stub}
      ${lib.optionalString (hasBuildScript source) "echo 'fn main() {}' > ${stub}/build.rs"}
    '';
  stubs = runCommand "${dependencyName}-stubs" { } (
    ''
      mkdir -p $out
      cp ${stubLockFile} $out/Cargo.lock
      ${lib.optionalString (!(lib.elem "." (lib.attrValues members))) ''
        cp ${manifest "Cargo.toml" (crate + "/Cargo.toml")} $out/Cargo.toml
      ''}
      ${lib.concatMapStrings stubMember (lib.attrValues members)}
    ''
    + lib.optionalString (platform != null) (
      ''
        mkdir -p $out/platform
      ''
      # A platform that is one crate has the folder ".", and the loop below copies its manifest.
      + lib.optionalString (!lib.elem "." platformFolders) ''
        cp ${manifest "Cargo.toml" (platform + "/Cargo.toml")} $out/platform/Cargo.toml
      ''
      + lib.concatMapStrings (
        folder:
        let
          source = platform + "/${folder}";
          stub = "$out/platform/${folder}";
        in
        stubLibrary source stub
      ) platformFolders
    )
    + lib.concatMapStrings (
      git:
      lib.optionalString (!lib.elem "." (lib.attrValues git.crates)) ''
        mkdir -p $out/${git.folder}
        cp ${manifest "Cargo.toml" (git.checkout + "/Cargo.toml")} $out/${git.folder}/Cargo.toml
      ''
      + lib.concatMapStrings (
        folder: stubLibrary (git.checkout + "/${folder}") "$out/${git.folder}/${folder}"
      ) (lib.attrValues git.crates)
    ) gitSources
    + lib.optionalString (loaderTree != null) (
      ''
        mkdir -p $out/loader
      ''
      + lib.optionalString (!lib.elem "." loaderFolders) ''
        cp ${manifest "Cargo.toml" (loaderTree + "/Cargo.toml")} $out/loader/Cargo.toml
      ''
      + lib.concatMapStrings (
        folder:
        let
          source = loaderTree + "/${folder}";
          stub = "$out/loader/${folder}";
        in
        stubLibrary source stub
      ) loaderFolders
    )
  );
  pathPatch =
    name: crates: path:
    let
      crateNames = lib.attrNames crates;
    in
    ''
      chmod u+w Cargo.toml
      manifests=(Cargo.toml ${
        lib.concatMapStringsSep " " (folder: lib.escapeShellArg "${folder}/Cargo.toml") (
          lib.remove "." (lib.attrValues members)
        )
      })
      url=$(sed -n -E 's/^(${lib.concatStringsSep "|" crateNames}) *=.*git *= *"([^"]*)".*/\2/p' "''${manifests[@]}" | head -n 1)
      if [ -z "$url" ]; then
        echo "error: Cargo.toml has no git dependency on the ${name}" >&2
        exit 1
      fi
      # The patch puts the local ${name} in place of its git source, also for the git dependencies of the app.
      printf '\n[patch."%s"]\n' "$url" >> Cargo.toml
      ${lib.concatStrings (
        lib.mapAttrsToList (crate: folder: ''
          echo '${crate} = { path = "${path}/${folder}" }' >> Cargo.toml
        '') crates
      )}
    '';
  platformPath = pathPatch "platform" platformCrates;
  loaderPath = pathPatch "loader" loaderCrates;
  # The stubs take the place of the git crates in the dependency build.
  gitStubs = ''
    chmod u+w Cargo.toml
    ${lib.concatMapStrings (git: ''
      printf '\n[patch."%s"]\n' ${lib.escapeShellArg git.url} >> Cargo.toml
      ${lib.concatStrings (
        lib.mapAttrsToList (name: folder: ''
          echo '${name} = { path = "${stubs}/${git.folder}/${folder}" }' >> Cargo.toml
        '') git.crates
      )}
    '') gitSources}
  '';
  cargoEnvironment = ''
    export CARGO_TARGET_${tv.cargoEnv}_LINKER=${compilers.linker}
    export CARGO_TARGET_${tv.cargoEnv}_RUSTFLAGS="${tv.rustFlags}"
    export CC_${tv.cargoEnvLower}=${compilers}/bin/tv-cc
    export CXX_${tv.cargoEnvLower}=${compilers}/bin/tv-c++
    export AR_${tv.cargoEnvLower}=${compilers}/bin/tv-ar
    export RANLIB_${tv.cargoEnvLower}=${compilers}/bin/tv-ranlib
    export CARGO_TARGET_${tv.cargoEnv}_RUNNER="${qemu-user}/bin/qemu-arm -L ${testRoot}"
  '';
  # The setup hook copies the vendored crates with new times, and cargo then runs their build scripts again.
  keepVendorTimes = ''
    find $cargoDepsCopy -exec touch -h -d @1 {} +
  '';
  common = {
    inherit version;
    # Git dependencies, such as the platform, come with the SSH access of the user.
    cargoDeps = rustPlatform.importCargoLock {
      inherit lockFile;
      allowBuiltinFetchGit = true;
    };
    nativeBuildInputs = [
      rustc-cross
      rustPlatform.cargoSetupHook
      binutils
      zstd
    ];
  }
  // env;
  dependencies = stdenv.mkDerivation (
    common
    // {
      pname = "${dependencyName}-dependencies";
      src = stubs;
      cargoDeps = rustPlatform.importCargoLock { lockFile = stubLockFile; };
      # Both builds must unpack to the same folder, or cargo builds the dependencies again.
      sourceRoot = "source";
      unpackPhase = "cp -r --no-preserve=mode ${stubs} source\nrunHook postUnpack";
      prePatch =
        keepVendorTimes
        + lib.optionalString (platform != null) (platformPath "${stubs}/platform")
        + lib.optionalString (loaderTree != null) (loaderPath "${stubs}/loader")
        + gitStubs;
      buildPhase = ''
        runHook preBuild
        ${cargoEnvironment}
        ${lib.concatMapStrings (command: ''
          cargo ${command} ${selectPackage} ${
            lib.optionalString (package != null) "--lib"
          } --offline ${profileFlag} --target ${tv.rustTarget}
        '') dependencyCommands}
        runHook postBuild
      '';
      # tar keeps the modification times, which cargo compares to find stale build scripts.
      installPhase = ''
        mkdir -p $out
        tar -c target | zstd -T0 -o $out/target.tar.zst
      '';
    }
  );
  # The dependency graph of the library for the third-party license file. It needs only the manifests.
  metadata = stdenv.mkDerivation (
    common
    // {
      pname = "${dependencyName}-metadata";
      src = stubs;
      sourceRoot = "source";
      unpackPhase = "cp -r --no-preserve=mode ${stubs} source\nrunHook postUnpack";
      # The licenses of the git crates need their real sources.
      prePatch =
        "cp --no-preserve=mode ${lockFile} Cargo.lock\n"
        + lib.optionalString (platform != null) (platformPath "${stubs}/platform")
        + lib.optionalString (loaderTree != null) (loaderPath "${stubs}/loader");
      nativeBuildInputs = common.nativeBuildInputs ++ [ python3 ];
      buildPhase = ''
        cargo metadata --offline --format-version 1 --filter-platform ${tv.rustTarget} > metadata.json
      '';
      installPhase = "python3 ${./licenses/third-party.py} collect metadata.json $out";
    }
  );
in
stdenv.mkDerivation (
  common
  // {
    inherit pname;
    nativeBuildInputs =
      common.nativeBuildInputs
      ++ lib.optionals (mode == "test") testInputs
      ++ lib.optional (tizen3 && glibcCheck != null) glibcCheck;
    src = crateSource;
    sourceRoot = "source";
    unpackPhase = "cp -r --no-preserve=mode ${crateSource} source\nrunHook postUnpack";
    prePatch =
      keepVendorTimes
      + ''
        zstd -d < ${dependencies}/target.tar.zst | tar -x
      ''
      + lib.optionalString usePathSources ''
        cp --no-preserve=mode ${lockFile} Cargo.lock
      ''
      + lib.optionalString (platform != null) (platformPath "${platformSource}")
      + lib.optionalString (loaderTree != null) (loaderPath "${loaderTree}");
    buildPhase = ''
      runHook preBuild
      ${cargoEnvironment}
      ${
        if mode == "clippy" then
          "cargo clippy ${selectPackage} --offline --target ${tv.rustTarget} --lib -- -D warnings"
        else if mode == "test" then
          "cargo test ${selectPackage} --offline --target ${tv.rustTarget} --lib --tests"
        else
          "cargo rustc ${selectPackage} --offline ${profileFlag} --target ${tv.rustTarget} --lib"
      }
      runHook postBuild
    '';
    installPhase =
      if mode == "clippy" || mode == "test" then
        "touch $out"
      else
        ''
          runHook preInstall
          readelf -h ${output}/${library} | grep -q 'soft-float ABI'
          if readelf -d ${output}/${library} | grep -q 'ld-linux-armhf'; then exit 1; fi
          ${
            lib.optionalString tizen3 ''
              if readelf -d ${output}/${library} | grep -q 'BIND_NOW'; then
                echo "${library}: the Tizen 3 library binds now" >&2
                exit 1
              fi
              if readelf -d ${output}/${library} | grep -qE 'FLAGS_1.*NOW'; then
                echo "${library}: the Tizen 3 library binds now" >&2
                exit 1
              fi
              if ! readelf -d ${output}/${library} | grep -qE '\(RUNPATH\).*\[\$ORIGIN\]'; then
                echo "${library}: the Tizen 3 library has no \$ORIGIN run path" >&2
                exit 1
              fi
              ${lib.optionalString (glibcCheck != null) "tv-glibc-check ${glibc} ${output}/${library}"}
            ''
          }
          install -Dm444 ${output}/${library} $out/${library}
          runHook postInstall
        '';
    passthru = { inherit dependencies metadata; };
  }
)
