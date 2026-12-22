# Nix with the tools of loader, for a PC without Nix. The store already holds the parts that cache.nixos.org does not have.
{
  lib,
  dockerTools,
  writeTextDir,
  nix,
  bashInteractive,
  coreutils,
  gnugrep,
  gnutar,
  gzip,
  xz,
  git,
  openssh,
  cacert,
  devShell,
  host,
  loader,
  netstandard,
  dotnet-sdk_6,
  version,
}:
dockerTools.buildLayeredImageWithNixDb {
  name = "tizenforge-loader";
  tag = version;
  contents = [
    nix
    bashInteractive
    coreutils
    gnugrep
    gnutar
    gzip
    xz
    git
    openssh
    cacert
    (writeTextDir "etc/passwd" (
      lib.concatLines (
        [ "root:x:0:0::/root:/bin/sh" ]
        ++ map (n: "nixbld${toString n}:x:${toString (30000 + n)}:30000::/var/empty:/bin/false") (
          lib.range 1 8
        )
      )
    ))
    (writeTextDir "etc/group" ''
      root:x:0:
      nixbld:x:30000:${lib.concatMapStringsSep "," (n: "nixbld${toString n}") (lib.range 1 8)}
    '')
    (writeTextDir "etc/nix/nix.conf" ''
      experimental-features = nix-command flakes
      build-users-group = nixbld
      sandbox = false
      accept-flake-config = false
    '')
    # The list keeps these paths in the store of the image, without links in its root.
    (writeTextDir "etc/tizenforge/store-paths" (
      lib.concatLines [
        host
        loader
        netstandard
        dotnet-sdk_6
        devShell.inputDerivation
      ]
    ))
  ];
  # Without the sandbox, the builds run as the users nixbld. They cannot make the folder /homeless-shelter, and Nix refuses a build after a build that made it.
  extraCommands = ''
    mkdir -m 1777 tmp
    mkdir -p root app
  '';
  config = {
    Env = [
      "HOME=/root"
      "USER=root"
      "SSL_CERT_FILE=${cacert}/etc/ssl/certs/ca-bundle.crt"
      "PATH=/bin"
    ];
    WorkingDir = "/app";
    Cmd = [
      "nix"
      "build"
    ];
  };
}
