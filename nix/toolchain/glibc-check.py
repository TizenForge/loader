"""Fails when an ELF file needs a glibc function that the given glibc version does not have."""

import pathlib
import re
import subprocess
import sys

target, libc, readelf, *roots = sys.argv[1:]
TARGET = tuple(map(int, target.split(".")))


def symbols(path):
    out = subprocess.run([readelf, "-W", "--dyn-syms", str(path)], capture_output=True, text=True, check=True).stdout
    for line in out.splitlines():
        fields = line.split()
        if len(fields) < 8 or not (match := re.fullmatch(r"([^@]+)@@?GLIBC_([\d.]+)", fields[7])):
            continue
        yield match[1], tuple(map(int, match[2].split("."))), fields[6] != "UND"


def elf(path):
    if path.is_symlink() or not path.is_file():
        return False
    with path.open("rb") as file:
        return file.read(4) == b"\x7fELF"


def files(root):
    root = pathlib.Path(root)
    return [root] if root.is_file() else sorted(filter(elf, root.rglob("*")))


# The loader ignores a version that glibc does not have, so a function counts when an old version of it exists.
known = {name for path in filter(elf, pathlib.Path(libc).glob("*.so*")) for name, version, defined in symbols(path) if defined and version <= TARGET}
missing = [f"{path}: {name}" for root in roots for path in files(root) if elf(path) for name in sorted({n for n, _, defined in symbols(path) if not defined} - known)]
if missing:
    sys.exit(f"glibc {target} has no such function:\n" + "\n".join(missing))
