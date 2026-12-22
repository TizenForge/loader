"""Writes the license texts and notices of the Rust crates that a library links, from the output of cargo metadata.

Usage: third-party.py collect METADATA_JSON OUTPUT_DIR
       third-party.py write SPDX_TEXT_DIR OUTPUT COLLECTED_DIR:PACKAGE[,PACKAGE...] ...
"""

import json
import re
import shutil
import sys
from pathlib import Path

LICENSE_FILE = re.compile(r"^(licen[cs]e|copying|notice|copyright|unlicense)", re.IGNORECASE)
SPDX_WORDS = {"AND", "OR", "WITH"}


def crates(metadata, roots):
    packages = {p["id"]: p for p in metadata["packages"]}
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    members = set(metadata["workspace_members"])
    todo = [i for i in members if packages[i]["name"] in roots]
    missing = set(roots) - {packages[i]["name"] for i in todo}
    if missing:
        sys.exit(f"third-party.py: no workspace member named {', '.join(sorted(missing))}")
    seen = set()
    while todo:
        node = nodes[todo.pop()]
        for dep in node["deps"]:
            # Build dependencies and proc macros run on the build machine only.
            if not any(kind["kind"] is None for kind in dep["dep_kinds"]):
                continue
            target_kinds = {k for t in packages[dep["pkg"]]["targets"] for k in t["kind"]}
            if "proc-macro" in target_kinds or dep["pkg"] in seen:
                continue
            seen.add(dep["pkg"])
            todo.append(dep["pkg"])
    # A path dependency is a crate of TizenForge, under the license of the package.
    return [packages[i] for i in seen if packages[i]["source"] is not None]


def license_files(folder, package):
    files = [f for f in folder.iterdir() if f.is_file() and LICENSE_FILE.match(f.name)]
    if package.get("license_file"):
        files.append(folder / package["license_file"])
    if (folder / "LICENSES").is_dir():
        files += [f for f in (folder / "LICENSES").iterdir() if f.is_file()]
    return sorted(set(files))


def collect(metadata_path, output):
    """Copies the license files out of the vendored crates, which exist only in the build folder."""
    metadata = json.loads(Path(metadata_path).read_text())
    Path(output).mkdir(parents=True, exist_ok=True)
    for number, package in enumerate(metadata["packages"]):
        folder = Path(package["manifest_path"]).parent
        package["license_files"] = []
        if package["source"] is None:
            continue
        for index, file in enumerate(license_files(folder, package)):
            target = Path(output) / "files" / str(number) / str(index)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(file, target)
            package["license_files"].append(str(target))
    (Path(output) / "metadata.json").write_text(json.dumps(metadata))


def texts(package, spdx):
    found = [Path(file).read_text(errors="replace") for file in package["license_files"]]
    if found:
        return found
    expression = package.get("license") or ""
    ids = [w for w in re.findall(r"[A-Za-z0-9.+-]+", expression) if w not in SPDX_WORDS]
    if not ids:
        sys.exit(f"third-party.py: {package['name']} {package['version']} has no license")
    for spdx_id in ids:
        file = spdx / f"{spdx_id.removesuffix('+')}.txt"
        if not file.is_file():
            sys.exit(f"third-party.py: no text for {spdx_id} of {package['name']} {package['version']}")
        found.append(file.read_text())
    return found


def write(spdx, output, *inputs):
    chosen = {}
    for item in inputs:
        path, roots = item.rsplit(":", 1)
        metadata = json.loads((Path(path) / "metadata.json").read_text())
        for package in crates(metadata, set(roots.split(","))):
            chosen[(package["name"], package["version"])] = package
    ordered = [chosen[key] for key in sorted(chosen)]
    users = {}
    for package in ordered:
        for text in texts(package, Path(spdx)):
            text = text.replace("\r\n", "\n").strip()
            users.setdefault(text, []).append(f"{package['name']} {package['version']}")

    rule = "=" * 80
    lines = [
        "Third-party Rust crates",
        "",
        "The libraries of this package contain the Rust crates below. Each crate keeps its own",
        "copyright and license. The license texts and notices of the crates follow the list.",
        "The Rust standard library has its notices in rust-std.html.",
        "",
    ]
    for package in ordered:
        source = package.get("repository") or f"https://crates.io/crates/{package['name']}"
        license = package.get("license") or "see the license text"
        lines.append(f"{package['name']} {package['version']}: {license}, {source}")
    for number, (text, names) in enumerate(users.items(), 1):
        lines += ["", rule, f"Text {number} of {len(users)}, used by: {', '.join(names)}", rule, "", text]
    Path(output).write_text("\n".join(lines) + "\n")


if sys.argv[1] == "collect":
    collect(*sys.argv[2:])
else:
    write(*sys.argv[2:])
