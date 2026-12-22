# The environment of a cargo build for the TV outside Nix. The developer shell and the dev command of an app use it, so
# they share the results in the target folder.
{
  toolchain,
  tv,
  qemu-user,
  testRoot,
}:
{
  CARGO_BUILD_TARGET = tv.rustTarget;
  "CARGO_TARGET_${tv.cargoEnv}_LINKER" = toolchain.linker;
  "CARGO_TARGET_${tv.cargoEnv}_RUSTFLAGS" = tv.rustFlags;
  # cargo test runs the ARM test binaries with qemu-arm, without binfmt or the files of the TV.
  "CARGO_TARGET_${tv.cargoEnv}_RUNNER" = "${qemu-user}/bin/qemu-arm -L ${testRoot}";
  "CC_${tv.cargoEnvLower}" = "tv-cc";
  "CXX_${tv.cargoEnvLower}" = "tv-c++";
  "AR_${tv.cargoEnvLower}" = "tv-ar";
  "RANLIB_${tv.cargoEnvLower}" = "tv-ranlib";
  # Fat LTO and one codegen unit make each build take about 30 s; nix build keeps them for releases and measurements.
  CARGO_PROFILE_RELEASE_LTO = "off";
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS = "16";
  CARGO_PROFILE_RELEASE_INCREMENTAL = "true";
  # The SSH library of cargo does not read the SSH configuration of the user, but git does.
  CARGO_NET_GIT_FETCH_WITH_CLI = "true";
}
