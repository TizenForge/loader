{
  runCommand,
  writeTextDir,
  testers,
  unzip,
  nativeApp,
  loader,
}:
# The build must refuse two different files with one name.
let
  common = {
    id = "test";
    name = "Test";
    prefix = "org.example";
    version = "0.2.0";
    prebuilt = "${loader}/libtfloader.so";
  };
  workspaceArgs = {
    inherit (common) id name prefix;
    workspace = ./test-workspace;
    package = "sample-service";
  };
  workspaceApp = nativeApp workspaceArgs;
  rejects = args: !(builtins.tryEval (nativeApp args).drvPath).success;
  twoApps =
    library:
    nativeApp (
      common
      // {
        extraApps = [
          {
            appId = "org.example.test.two";
            name = "Two";
            inherit library;
          }
        ];
      }
    );
  otherLibrary = writeTextDir "libtfloader.so" "another library";
  withFiles = extraFiles: nativeApp (common // { inherit extraFiles; });
  folder = runCommand "folder" { } ''
    mkdir -p $out/real
    echo text > $out/real/file
    ln -s real $out/link
  '';
  merged = withFiles [
    {
      source = folder;
      target = "res/app";
    }
  ];
  overwritten = withFiles [
    {
      source = "${otherLibrary}/libtfloader.so";
      target = "bin/TizenForge.Loader.dll";
    }
  ];
  shared = nativeApp (
    removeAttrs common [ "prebuilt" ]
    // {
      sharedLibrary = "/opt/usr/apps/org.example.provider/shared/res/libprovider.so";
    }
  );
  withContext = context: nativeApp (common // { inherit context; });
  sdkApp = withContext "sdk";
  rootApp = withContext "root";
  exactApp = withContext {
    uid = 5001;
    gid = 100;
    groups = [
      "audio"
      "video"
    ];
    capabilities = [
      "cap_net_bind_service"
      "cap_kill"
    ];
    smack = "User::Pkg::org.example.test";
  };
  extraContextApp = nativeApp (
    common
    // {
      extraApps = [
        {
          appId = "org.example.test.two";
          name = "Two";
          library = "${loader}/libtfloader.so";
          context = "root";
        }
      ];
    }
  );
  bootApp = nativeApp (
    common
    // {
      extraApps = [
        {
          appId = "org.example.test.boot";
          name = "Boot";
          library = "${loader}/libtfloader.so";
          service = true;
          onBoot = true;
        }
      ];
    }
  );
  metadataApp = nativeApp (
    common
    // {
      metadata."http://samsung.com/tv/metadata/use.network" = "true";
    }
  );
  licensedApp = nativeApp (
    common // { licenses."OFL.txt" = "${writeTextDir "OFL.txt" "font license"}/OFL.txt"; }
  );
  hiddenApp = nativeApp (
    common
    // {
      nodisplay = true;
      splashScreen = false;
    }
  );
  badContextName = withContext "exact:uid=0;gid=0;smack=User";
  badContextCap = withContext {
    uid = 0;
    gid = 0;
    capabilities = [ "cap_fake" ];
    smack = "User";
  };
  badContextNameRejected = !(builtins.tryEval (builtins.seq badContextName.drvPath true)).success;
  badContextCapRejected = !(builtins.tryEval (builtins.seq badContextCap.drvPath true)).success;
in
assert rejects (workspaceArgs // { package = "missing"; });
assert rejects (builtins.removeAttrs workspaceArgs [ "package" ]);
assert rejects (workspaceArgs // { crate = ./test-workspace; });
assert badContextNameRejected;
assert badContextCapRejected;
runCommand "tizenforge-native-app-test" { nativeBuildInputs = [ unzip ]; } ''
  unzip -p ${workspaceApp}/org.example.test.tpk tizen-manifest.xml > workspace.xml
  grep -qF 'version="1.2.3"' workspace.xml
  grep -qF 'value="libsample_entry.so"' workspace.xml
  unzip -l ${workspaceApp}/org.example.test.tpk | grep -q 'res/app/libsample_entry.so$'
  [ -e ${withFiles [ ]}/org.example.test.tpk ]
  [ -e ${twoApps "${loader}/libtfloader.so"}/org.example.test.tpk ]
  unzip -l ${withFiles [ ]}/org.example.test.tpk > main.txt
  [ "$(awk '$4 ~ /\.dll$/ {print $4}' main.txt)" = bin/TizenForge.Loader.dll ]
  ! grep -q ' res/app/libtfroot.so$' main.txt
  for file in LICENSE README.txt THIRD-PARTY.txt rust-std.html; do grep -q " res/licenses/$file$" main.txt; done
  unzip -p ${withFiles [ ]}/org.example.test.tpk res/licenses/README.txt | grep -qF 'tag v0.2.0'
  unzip -p ${licensedApp}/org.example.test.tpk res/licenses/OFL.txt | grep -qx 'font license'
  unzip -p ${rootApp}/org.example.test.tpk res/licenses/THIRD-PARTY.txt | grep -q '^base64 '
  unzip -p ${withFiles [ ]}/org.example.test.tpk tizen-manifest.xml > main.xml
  grep -qF 'appid="org.example.test" exec="TizenForge.Loader.dll" type="dotnet"' main.xml
  grep -qF 'key="tizenforge.loader.library" value="libtfloader.so"' main.xml
  ! grep -qF 'key="tizenforge.loader.context"' main.xml
  grep -qF '<metadata key="http://samsung.com/tv/metadata/use.network" value="false"/>' main.xml
  ! grep -qF 'metadata/on-boot' main.xml
  unzip -p ${bootApp}/org.example.test.tpk tizen-manifest.xml > boot.xml
  [ "$(grep -c 'key="http://tizenforge.github.io/metadata/on-boot" value="true"' boot.xml)" = 1 ]
  grep -qF 'taskmanage="true" nodisplay="false" splash-screen-display="true"' main.xml
  unzip -p ${hiddenApp}/org.example.test.tpk tizen-manifest.xml | grep -qF 'taskmanage="false" nodisplay="true" splash-screen-display="false"'
  unzip -p ${metadataApp}/org.example.test.tpk tizen-manifest.xml > network.xml
  grep -qF '<metadata key="http://samsung.com/tv/metadata/use.network" value="true"/>' network.xml
  [ "$(grep -c use.network network.xml)" = 1 ]
  unzip -p ${sdkApp}/org.example.test.tpk tizen-manifest.xml | grep -qF 'key="tizenforge.loader.context" value="sdk"'
  unzip -l ${sdkApp}/org.example.test.tpk | grep -q ' res/app/libtfroot.so$'
  unzip -p ${rootApp}/org.example.test.tpk tizen-manifest.xml | grep -qF 'key="tizenforge.loader.context" value="root"'
  unzip -l ${rootApp}/org.example.test.tpk | grep -q ' res/app/libtfroot.so$'
  unzip -p ${exactApp}/org.example.test.tpk tizen-manifest.xml > exact.xml
  grep -qF 'key="tizenforge.loader.context" value="exact:uid=5001;gid=100;groups=audio,video;caps=cap_net_bind_service,cap_kill;smack=User::Pkg::org.example.test"' exact.xml
  unzip -l ${exactApp}/org.example.test.tpk | grep -q ' res/app/libtfroot.so$'
  unzip -p ${extraContextApp}/org.example.test.tpk tizen-manifest.xml > extra.xml
  [ "$(grep -cF 'key="tizenforge.loader.context"' extra.xml)" = 1 ]
  grep -qF 'key="tizenforge.loader.context" value="root"' extra.xml
  unzip -l ${extraContextApp}/org.example.test.tpk | grep -q ' res/app/libtfroot.so$'
  unzip -l ${twoApps "${loader}/libtfloader.so"}/org.example.test.tpk > two.txt
  [ "$(awk '$4 ~ /\.dll$/ {print $4}' two.txt)" = bin/TizenForge.Loader.dll ]
  unzip -p ${twoApps "${loader}/libtfloader.so"}/org.example.test.tpk tizen-manifest.xml > two.xml
  [ "$(grep -cF 'exec="TizenForge.Loader.dll"' two.xml)" = 3 ]
  [ "$(grep -cF 'key="tizenforge.loader.library" value="libtfloader.so"' two.xml)" = 3 ]
  grep -m 1 -F '<ui-application' two.xml | grep -qF 'appid="org.example.test.first"'
  ! grep -qF 'org.example.test.first' main.xml
  ! grep -qF 'org.example.test.first' boot.xml
  grep -qF 'res/app/libtfloader.so: the package has two different files with this name' \
    ${testers.testBuildFailure (twoApps "${otherLibrary}/libtfloader.so")}/testBuildFailure.log
  for file in res/app/libtfloader.so res/app/real/file res/app/link/file; do
    unzip -l ${merged}/org.example.test.tpk | grep -q " $file\$"
  done
  grep -qF 'bin/TizenForge.Loader.dll: the package has two different files with this name' \
    ${testers.testBuildFailure overwritten}/testBuildFailure.log
  unzip -l ${shared}/org.example.test.tpk > shared.txt
  ! grep -q ' res/app/' shared.txt
  [ "$(awk '$4 ~ /\.dll$/ {print $4}' shared.txt)" = bin/TizenForge.Loader.dll ]
  unzip -p ${shared}/org.example.test.tpk tizen-manifest.xml | grep -qF 'key="tizenforge.loader.library" value="/opt/usr/apps/org.example.provider/shared/res/libprovider.so"'
  touch $out
''
