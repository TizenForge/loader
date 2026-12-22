{
  lib,
  dotnetProject,
  netstandard,
}:
dotnetProject {
  pname = "tizenforge-host";
  src = lib.fileset.toSource {
    root = ../dotnet;
    fileset = lib.fileset.unions [
      ../dotnet/Loader.cs
      ../dotnet/Program.cs
      ../dotnet/TizenForge.Loader.csproj
    ];
  };
  build = ''
    dotnet build TizenForge.Loader.csproj -c Release -o out -p:NetStandardPackages=${netstandard}
  '';
  install = ''
    install -Dm444 -t $out out/TizenForge.Loader.dll
  '';
}
