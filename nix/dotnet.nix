# Builds a .NET project with SDK 6. The project file sets the target: .NET Standard 2.0 for Tizen 4.0, or .NET 6 for Tizen 7.
{
  stdenvNoCC,
  dotnet-sdk_6,
}:
{
  pname,
  src,
  build,
  install,
}:
stdenvNoCC.mkDerivation {
  inherit pname src;
  version = "0.1.0";
  nativeBuildInputs = [ dotnet-sdk_6 ];
  env = {
    DOTNET_CLI_TELEMETRY_OPTOUT = "1";
    DOTNET_NOLOGO = "1";
    DOTNET_SKIP_FIRST_TIME_EXPERIENCE = "1";
  };
  buildPhase = ''
    runHook preBuild
    export HOME=$TMPDIR
    ${build}
    runHook postBuild
  '';
  installPhase = ''
    runHook preInstall
    ${install}
    runHook postInstall
  '';
}
