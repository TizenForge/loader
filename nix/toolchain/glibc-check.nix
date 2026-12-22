# tv-glibc-check <glibc version> <files or folders>: fails when an ELF file needs a glibc function that this glibc version does not have.
{
  writeShellScriptBin,
  python3,
  binutils,
  glibc,
}:
writeShellScriptBin "tv-glibc-check" ''
  exec ${python3}/bin/python3 -I ${./glibc-check.py} "$1" ${glibc}/lib ${binutils}/bin/readelf "''${@:2}"
''
