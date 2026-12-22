import argparse
import os
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
# python3 -I does not add the folder of the script to the path.
sys.path.insert(0, str(HERE))
from tizen_sign import sign_archive  # noqa: E402

CERTIFICATES = HERE / "certificates"
# The public development certificates: the sample author of vitalets/docker-tizen-webos-sdk and the Tizen public distributor.
PUBLIC = (CERTIFICATES / "author.p12", CERTIFICATES / "distributor.p12", "developer", "tizenpkcs12passfordsigner")


def certificates():
    folder = os.environ.get("TV_SIGN_DIR")
    if not folder:
        return PUBLIC
    folder = Path(folder)
    password = (folder / "password").read_text().strip()
    return folder / "author.p12", folder / "distributor.p12", password, password


def main():
    parser = argparse.ArgumentParser(description="Sign a .tpk or .wgt with TV_SIGN_DIR, or with the public development certificates.")
    parser.add_argument("package", type=Path)
    parser.add_argument("output", type=Path, nargs="?")
    args = parser.parse_args()
    output = args.output or Path.cwd() / args.package.name
    if output.resolve() == args.package.resolve():
        sys.exit("tizenforge-sign: give an output that is not the package")
    author, distributor, author_password, distributor_password = certificates()
    sign_archive(args.package, output, author, distributor, author_password, distributor_password)
    print(output)


if __name__ == "__main__":
    main()
