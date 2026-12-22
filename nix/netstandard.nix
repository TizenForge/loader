{ fetchurl, linkFarm }:
linkFarm "netstandard-packages" {
  "netstandard.library.2.0.3.nupkg" = fetchurl {
    url = "https://api.nuget.org/v3-flatcontainer/netstandard.library/2.0.3/netstandard.library.2.0.3.nupkg";
    hash = "sha256-Prh2RPebz/s8AzHb2sPHg3Jl8s31inv9k+Qxd293ybo=";
  };
  "microsoft.netcore.platforms.1.1.0.nupkg" = fetchurl {
    url = "https://api.nuget.org/v3-flatcontainer/microsoft.netcore.platforms/1.1.0/microsoft.netcore.platforms.1.1.0.nupkg";
    hash = "sha256-FeM40ktcObQJk4nMYShB61H/E8B7tIKfl9ObJ0IOcCM=";
  };
}
