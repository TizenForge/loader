{
  lib,
  dotnetProject,
  loader,
  start,
}:
# Tests how TizenForge.Loader maps the loader and finds the package folder. The code is the same for 32 and 64 bits.
dotnetProject {
  pname = "tizenforge-host-test";
  src = lib.fileset.toSource {
    root = ../dotnet;
    fileset = lib.fileset.unions [
      ../dotnet/Loader.cs
      ../dotnet/Program.cs
      ../dotnet/tests
    ];
  };
  build = ''
    dotnet build tests/LoaderTest.csproj -c Release -o out
    dotnet out/LoaderTest.dll ${loader}/libtfloader.so ${start} | tee result
  '';
  install = ''
    install -Dm444 -t $out result
  '';
}
