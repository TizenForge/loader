{
  lib,
  callPackage,
  stdenv,
  stdenvNoCC,
  runCommand,
  writeShellApplication,
  coreutils,
  diffutils,
  findutils,
  binutils,
  zip,
  qemu-user,
  python3,
  spdx-license-list-data,
  rustc-cross,
  toolchain,
  testRoot,
  host,
  loader,
  signer,
  tv,
  rootLibrary,
  rootLibraryTizen3 ? rootLibrary,
  rootMetadata,
  nativeHost ? null,
  dotnetHost ? null,
  glibcCheck ? null,
  capabilities,
  source ? null,
}:
args@{
  crate ? null,
  workspace ? null,
  package ? null,
  platform ? null,
  prebuilt ? null,
  sharedLibrary ? null,
  version ? null,
  id,
  name,
  icon ? null,
  prefix ? null,
  packageId ? "${prefix}.${id}",
  appId ? packageId,
  privileges ? [ ],
  service ? false,
  onBoot ? false,
  autoRestart ? false,
  nodisplay ? false,
  splashScreen ? true,
  # The default is false for a hidden app, as for the hidden system popups of the TV.
  taskmanage ? null,
  context ? "owner",
  metadata ? { },
  # The Tizen 3 profile builds for glibc 2.20 with the native host and lazy binding.
  tizen3 ? false,
  glibc ? (if tizen3 then "2.20" else tv.glibc),
  env ? { },
  # Programs that the tests of the app run on the build machine, for example an SSH client.
  testInputs ? [ ],
  extraFiles ? [ ],
  extraApps ? [ ],
  # The license files of parts that are not Rust crates, as file names in res/licenses and their sources.
  licenses ? { },
  license ? null,
  repository ? "https://github.com/TizenForge",
  # The git tag of the source. The default is v and the version.
  tag ? null,
}:
let
  root = if workspace != null then workspace else crate;
  members = import ./cargo-members.nix { inherit lib; } root;
  member =
    if workspace == null then
      root
    else
      root + "/${members.${package} or (throw "nativeApp: no workspace member named ${package}")}";
  cargo = lib.importTOML (member + "/Cargo.toml");
  attribute =
    name: fallback:
    let
      value = cargo.package.${name} or fallback;
    in
    if value.workspace or false then
      (lib.importTOML (root + "/Cargo.toml")).workspace.package.${name}
    else
      value;
  version = args.version or (attribute "version" null);
  versionParts = map lib.toInt (lib.splitString "." version);
  validVersion =
    builtins.match "[0-9]+\\.[0-9]+\\.[0-9]+" version != null
    && lib.elemAt versionParts 0 <= 255
    && lib.elemAt versionParts 1 <= 255
    && lib.elemAt versionParts 2 <= 65535;

  fileName = file: builtins.unsafeDiscardStringContext (baseNameOf file);
  library =
    if prebuilt != null then
      fileName prebuilt
    else
      "lib${lib.replaceStrings [ "-" ] [ "_" ] (cargo.lib.name or cargo.package.name)}.so";
  compilers = toolchain.override { glibcVersion = glibc; };
  nativeLibrary =
    mode:
    callPackage ./native-library.nix
      {
        inherit
          rustc-cross
          testRoot
          tv
          glibcCheck
          ;
        toolchain = compilers;
      }
      {
        pname = "${packageId}-native${lib.optionalString (mode != "release") "-${mode}"}";
        inherit mode package members;
        crate = root;
        inherit
          version
          library
          platform
          glibc
          env
          testInputs
          tizen3
          ;
        loaderSource = source;
      };

  native = nativeLibrary "release";
  mainLibrary =
    native:
    if sharedLibrary != null then
      sharedLibrary
    else if prebuilt != null then
      prebuilt
    else
      "${native}/${library}";
  mainApp = {
    inherit
      appId
      name
      service
      onBoot
      autoRestart
      nodisplay
      splashScreen
      taskmanage
      ;
    icon = if icon == null then null else "${id}.png";
    library = mainLibrary native;
    shared = sharedLibrary != null;
    context = contextText;
    inherit metadata;
  };
  extraAppDefaults = {
    shared = false;
    nodisplay = false;
    splashScreen = true;
    taskmanage = null;
    service = false;
    onBoot = false;
    autoRestart = false;
    icon = null;
    context = "owner";
    metadata = { };
  };
  otherApps = map (app: extraAppDefaults // app) extraApps;
  # A shared library stays in the package that provides it, so the app loads it by its path on the TV.
  runName = app: if app.shared then app.library else fileName app.library;
  entryName = if tizen3 then "libtfhost.so" else "TizenForge.Loader.dll";
  # The app database of Samsung has one row for a package, with the first UI app and the last UI app. A launch of the
  # first one starts the last one. So a package with more UI apps gets a hidden first one, which nothing starts.
  uiApps = lib.filter (app: !app.service) (otherApps ++ [ mainApp ]);
  redirected = lib.optional (lib.length uiApps > 1) (
    lib.last uiApps
    // {
      appId = "${packageId}.first";
      nodisplay = true;
      splashScreen = false;
      taskmanage = false;
    }
  );
  apps = map (
    app:
    app
    // {
      # Tizen 3 AUL execs a service-application's exec file directly, so it must be the tfhost
      # executable; libtfhost.so has entry 0 and crashes. A ui-application is dlopened, so it keeps
      # libtfhost.so. On Tizen 4+ every app uses the .NET host entry.
      exec = if tizen3 && app.service then "tfhost" else entryName;
      libraryName = runName app;
    }
  ) (redirected ++ otherApps ++ [ mainApp ]);

  contextText =
    if lib.isString context then
      if
        lib.elem context [
          "owner"
          "sdk"
          "root"
        ]
      then
        context
      else if lib.hasPrefix "exact:" context then
        throw "nativeApp: give exact permissions as an attribute set with uid, gid, groups, capabilities and smack"
      else
        throw "nativeApp: the context must be owner, sdk, root or an exact attribute set"
    else if lib.isAttrs context then
      let
        uid = context.uid or (throw "nativeApp: the exact context needs uid");
        gid = context.gid or (throw "nativeApp: the exact context needs gid");
        smack = context.smack or (throw "nativeApp: the exact context needs smack");
        groups = context.groups or [ ];
        caps = context.capabilities or [ ];
        validGroup = name: builtins.isString name && builtins.match "[a-zA-Z0-9_-]+" name != null;
        badGroup = lib.findFirst (name: !(validGroup name)) null groups;
        badCap = lib.findFirst (name: !(builtins.elem name capabilities)) null caps;
      in
      assert lib.assertMsg (
        builtins.isInt uid && uid >= 0 && uid <= 4294967295
      ) "nativeApp: the exact context uid must be 0 to 4294967295";
      assert lib.assertMsg (
        builtins.isInt gid && gid >= 0 && gid <= 4294967295
      ) "nativeApp: the exact context gid must be 0 to 4294967295";
      assert lib.assertMsg (
        builtins.isString smack && builtins.match "[A-Za-z0-9:_.-]+" smack != null
      ) "nativeApp: the exact context smack must use a-z A-Z 0-9 : _ . -";
      assert lib.assertMsg (
        builtins.isList groups && badGroup == null
      ) "nativeApp: the exact context groups must be a list of group names";
      assert lib.assertMsg (
        builtins.isList caps && badCap == null
      ) "nativeApp: the exact context capabilities must be a list of capability names";
      "exact:uid=${toString uid};gid=${toString gid};groups=${lib.concatStringsSep "," groups};caps=${lib.concatStringsSep "," caps};smack=${smack}"
    else
      throw "nativeApp: context must be a name or an attribute set";

  manifest = callPackage ./manifest.nix { } {
    inherit
      packageId
      version
      apps
      privileges
      ;
    appType = if tizen3 then "capp" else "dotnet";
    apiVersion = if tizen3 then "3.0" else "4";
    profile = if tizen3 then "tv" else "tv-samsung";
  };
  usesRoot =
    contextText != "owner" || lib.any (app: app.context != null && app.context != "owner") apps;
  projectLicense =
    if license != null then
      license
    else if root != null && builtins.pathExists (root + "/LICENSE") then
      root + "/LICENSE"
    else
      ../LICENSE;
  metadataInputs =
    lib.optional (root != null)
      "${native.metadata}:${if package != null then package else cargo.package.name}"
    ++ lib.optional usesRoot "${rootMetadata}:tizenforge-root"
    ++ lib.optional tizen3 "${rootMetadata}:tizenforge-host";
  licenseFolder = runCommand "${packageId}-licenses" { nativeBuildInputs = [ python3 ]; } ''
    mkdir $out
    cp ${projectLicense} $out/LICENSE
    cp ${rustc-cross}/share/doc/rust/COPYRIGHT-library.html $out/rust-std.html
    python3 ${./licenses/third-party.py} write ${spdx-license-list-data.text}/text $out/THIRD-PARTY.txt ${toString metadataInputs}
    ${lib.concatStrings (
      lib.mapAttrsToList (target: source: ''
        cp -rL --no-preserve=mode ${source} $out/${lib.escapeShellArg target}
      '') licenses
    )}
    cat > $out/README.txt <<'EOF'
    ${name} ${version} (${packageId})

    The license of this package is in LICENSE. THIRD-PARTY.txt and rust-std.html have the notices of the Rust code.
    The other files in this folder have the licenses and source notes of other third-party parts.
    The source code is at ${repository}, tag ${
      if tag != null then tag else "v${version}"
    }. flake.lock in the source pins all other inputs.
    EOF
  '';
  addApp = library: app: ''
    ${
      lib.optionalString (!app.shared) ''
        checkLibrary ${library}
        add_files ${library} res/app/${fileName app.library}
      ''
    }
  '';
  # The libraries of the workspace by file name, so the dev command builds the library of an extra app with cargo too.
  workspaceLibraries = lib.concatMapAttrs (
    name: folder:
    let
      member = lib.importTOML (root + "/${folder}/Cargo.toml");
    in
    lib.optionalAttrs (lib.elem "cdylib" (member.lib.crate-type or [ ])) {
      "lib${lib.replaceStrings [ "-" ] [ "_" ] (member.lib.name or name)}.so" = name;
    }
  ) (lib.optionalAttrs (workspace != null) members);
  devLibraries = lib.filterAttrs (
    name: _: lib.any (app: !app.shared && fileName app.library == name) otherApps
  ) workspaceLibraries;
  # Packs the folder pkg into the .tpk file. The shell variable library is the library of the main app.
  packCommands = packWith (app: app.library);
  packWith = libraryOf: ''
    checkLibrary() {
      ${
        if tizen3 then
          ''
            local library=$1
            if ! readelf -h "$library" | grep -q 'soft-float ABI'; then
              echo "pack: $library is not a library for the TV" >&2
              exit 1
            fi
            if readelf -d "$library" | grep -q 'BIND_NOW'; then
              echo "pack: $library binds now, which glibc 2.20 cannot load" >&2
              exit 1
            fi
            if readelf -d "$library" | grep -qE 'FLAGS_1.*NOW'; then
              echo "pack: $library binds now, which glibc 2.20 cannot load" >&2
              exit 1
            fi
            if ! readelf -d "$library" | grep -qE '\(RUNPATH\).*\[\$ORIGIN\]'; then
              echo "pack: $library has no \$ORIGIN run path" >&2
              exit 1
            fi
            tv-glibc-check ${glibc} "$library"
          ''
        else
          ":"
      }
    }
    add_files() {
      local source=$1 target=pkg/$2 file
      while IFS= read -r file; do
        file=''${file:+/$file}
        if [ -e "$target$file" ] && ! cmp -s "$source$file" "$target$file"; then
          echo "''${target#pkg/}$file: the package has two different files with this name" >&2
          exit 1
        fi
      done < <(find -L "$source" -type f -printf '%P\n')
      mkdir -p "$(dirname "$target")"
      cp -rfLT --no-preserve=mode "$source" "$target"
    }
    ${addApp "\"$library\"" mainApp}
    mkdir -p pkg/bin
    ${
      if tizen3 then
        "cp ${nativeHost}/lib/libtfhost.so ${nativeHost}/bin/tfhost pkg/bin/"
      else
        "cp ${host}/TizenForge.Loader.dll ${loader}/libtfloader.so ${dotnetHost}/bin/tfdotnet pkg/bin/"
    }
    add_files ${licenseFolder} res/licenses
    ${lib.optionalString usesRoot ''
      mkdir -p pkg/res/app
      cp ${if tizen3 then rootLibraryTizen3 else rootLibrary}/lib/libtfroot.so pkg/res/app/libtfroot.so
    ''}
    ${lib.optionalString (icon != null) "add_files ${icon} shared/res/${id}.png"}
    ${lib.concatMapStrings (app: addApp (libraryOf app) app) otherApps}
    cp ${manifest} pkg/tizen-manifest.xml
    ${lib.concatMapStrings (f: ''
      add_files ${f.source} ${lib.escapeShellArg f.target}
    '') extraFiles}
    chmod -R u+w,go-w pkg
    find pkg -exec touch -h -d @315532800 {} +
    (cd pkg && find . -mindepth 1 | LC_ALL=C sort | zip -qX ../${packageId}.tpk -@)
  '';
  # Checks and packs the library in the shell variable library into the folder in the shell variable out.
  packLibrary = commands: ''
    if ! readelf -h "$library" | grep -q 'soft-float ABI'; then
      echo "pack: $library is not a library for the TV" >&2
      exit 1
    fi
    ${
      lib.optionalString tizen3 ''
        if readelf -d "$library" | grep -q 'BIND_NOW'; then
          echo "pack: $library binds now, which glibc 2.20 cannot load" >&2
          exit 1
        fi
        if readelf -d "$library" | grep -qE 'FLAGS_1.*NOW'; then
          echo "pack: $library binds now, which glibc 2.20 cannot load" >&2
          exit 1
        fi
        if ! readelf -d "$library" | grep -qE '\(RUNPATH\).*\[\$ORIGIN\]'; then
          echo "pack: $library has no \$ORIGIN run path" >&2
          exit 1
        fi
        tv-glibc-check ${glibc} "$library"
      ''
    }
    # zip stores the local time, and the Nix build runs in UTC.
    export TZ=UTC
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT
    cd "$work"
    ${commands}
    install -m644 ${packageId}.tpk "$out/"
    echo "$out/${packageId}.tpk"
  '';
  packTools =
    [
      coreutils
      diffutils
      findutils
      binutils
      zip
    ]
    ++ lib.optional (tizen3 && glibcCheck != null) glibcCheck;
  # Packs a library that cargo built outside Nix, for example in the shell of loader.
  pack = writeShellApplication {
    name = "pack";
    runtimeInputs = packTools;
    text = ''
      ${lib.optionalString (sharedLibrary != null) ''
        echo "pack: the app uses a shared library, so build it with nix build" >&2
        exit 1
      ''}
      library=$(realpath "''${1:-${
        if root != null then "target/${tv.rustTarget}/release/${library}" else toString prebuilt
      }}")
      out=$(realpath "''${2:-.}")
      ${packLibrary packCommands}
    '';
  };
  # Builds the libraries with cargo in the current folder, the root of the crate or the workspace, and packs them.
  # It uses the target folder of the developer shell, so only a changed crate builds again.
  dev = writeShellApplication {
    name = "dev";
    runtimeInputs = packTools ++ [
      rustc-cross
      compilers
      stdenv.cc
    ];
    runtimeEnv =
      import ./dev-environment.nix {
        toolchain = compilers;
        inherit
          tv
          qemu-user
          testRoot
          ;
      }
      // env;
    text = ''
      out=''${1:-target/dev}
      export ZIG_GLOBAL_CACHE_DIR="''${ZIG_GLOBAL_CACHE_DIR:-''${XDG_CACHE_HOME:-$HOME/.cache}/zig}"
      # One command for each library keeps the features of its crates equal to the features of the Nix build.
      ${lib.concatMapStrings (name: ''
        cargo build --release --lib ${lib.optionalString (name != null) "--package ${name}"}
      '') (lib.unique ([ package ] ++ lib.attrValues devLibraries))}
      mkdir -p "$out"
      out=$(realpath "$out")
      libraries=$(realpath "''${CARGO_TARGET_DIR:-target}/${tv.rustTarget}/release")
      library=$libraries/${library}
      ${packLibrary (
        packWith (
          app:
          if devLibraries ? ${fileName app.library} then
            "\"$libraries\"/${fileName app.library}"
          else
            app.library
        )
      )}
    '';
  };
in
assert lib.assertMsg (tizen3 -> nativeHost != null)
  "nativeApp: the tizen3 profile needs the nativeHost attribute";
assert lib.assertMsg (!tizen3 -> dotnetHost != null)
  "nativeApp: the default profile needs the dotnetHost attribute";
assert lib.assertMsg (
  lib.count (x: x != null) [
    crate
    workspace
    prebuilt
    sharedLibrary
  ] == 1
) "nativeApp: give a crate, a workspace, a prebuilt library or a shared library";
assert lib.assertMsg (
  (workspace == null) == (package == null)
) "nativeApp: give workspace and package together";
assert lib.assertMsg (
  sharedLibrary == null || lib.hasPrefix "/" sharedLibrary
) "nativeApp: the shared library must be an absolute path on the TV";
assert lib.assertMsg (
  if args ? packageId then packageId != "" else prefix != null && prefix != ""
) "nativeApp: give a prefix or a packageId";
assert lib.assertMsg (
  builtins.match "[a-zA-Z0-9._-]+" packageId != null
  && lib.stringLength packageId >= 3
  && lib.stringLength packageId <= 127
) "nativeApp: the package ID ${packageId} must use a-z A-Z 0-9 . - _ and have 3 to 127 characters";
assert lib.assertMsg (lib.all (
  app: app.service || !(app.onBoot || app.autoRestart)
) apps) "nativeApp: onBoot and autoRestart need a service";
assert lib.assertMsg validVersion
  "nativeApp: the version ${version} must be x.y.z with x and y at most 255 and z at most 65535";
let
  # The attribute debug builds the app with the dev profile of cargo, which builds fast and keeps the debug assertions.
  # The attribute checks has the checks of an app for nix flake check: the debug build, clippy, the tests and rustfmt.
  tpk =
    native: debug:
    stdenvNoCC.mkDerivation (finalAttrs: {
      pname = packageId + lib.optionalString debug "-debug";
      inherit version;
      dontUnpack = true;
      nativeBuildInputs = [ zip ] ++ lib.optionals tizen3 [ binutils ] ++ lib.optional (tizen3 && glibcCheck != null) glibcCheck;
      buildPhase = ''
        runHook preBuild
        library=${mainLibrary native}
        ${packCommands}
        runHook postBuild
      '';
      installPhase = ''
        runHook preInstall
        install -Dm444 -t $out ${packageId}.tpk
        cp -r pkg $out/unsigned
        runHook postInstall
      '';
      passthru = rec {
        inherit
          packageId
          appId
          version
          native
          pack
          licenseFolder
          ;
        # Without an argument, sign signs this package into the current folder.
        sign = writeShellApplication {
          name = "sign";
          runtimeInputs = [ signer ];
          text = ''
            if [ $# -eq 0 ]; then
              set -- ${finalAttrs.finalPackage}/${packageId}.tpk
            fi
            exec tizenforge-sign "$@"
          '';
        };
        apps = lib.mapAttrs (_: program: {
          type = "app";
          program = lib.getExe program;
        }) { inherit sign pack; };
      }
      // lib.optionalAttrs (!debug && root != null) rec {
        inherit dev;
        debug = tpk (nativeLibrary "debug") true;
        checks = {
          inherit debug;
          clippy = nativeLibrary "clippy";
          tests = nativeLibrary "test";
          format = runCommand "${packageId}-format" { nativeBuildInputs = [ rustc-cross ]; } ''
            cd ${member}
            rustfmt --check ${
              lib.optionalString (builtins.pathExists (
                root + "/rustfmt.toml"
              )) "--config-path ${root + "/rustfmt.toml"}"
            } --edition ${attribute "edition" "2021"} ${
              lib.concatStringsSep " " (
                [ (cargo.lib.path or "src/lib.rs") ]
                ++ lib.optional (builtins.pathExists (member + "/build.rs")) "build.rs"
              )
            }
            touch $out
          '';
        };
      };
    });
in
tpk native false
