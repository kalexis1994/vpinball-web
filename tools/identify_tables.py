"""Match local tables to the offline catalog using only verified VPX bytes."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import zipfile

ROOT = Path(__file__).resolve().parents[1]
CATALOG = ROOT / "data" / "tables"
CLI = ROOT / "target" / "release" / ("vpw-package.exe" if os.name == "nt" else "vpw-package")


def digest(source):
    sha = hashlib.sha256()
    while block := source.read(1024 * 1024):
        sha.update(block)
    return sha.hexdigest()


def identify(path):
    suffix = path.suffix.lower()
    if suffix == ".vpx":
        with path.open("rb") as source:
            yield path.name, path.stat().st_size, digest(source)
    elif suffix in (".vpw", ".vpb"):
        subprocess.run([CLI, "verify", path], stdout=subprocess.DEVNULL, check=True)
        table = json.loads(subprocess.check_output([CLI, "list", path]))["files"][0]
        yield path.name, table["original_size"], table["sha256"]
    elif suffix == ".zip":
        with zipfile.ZipFile(path) as archive:
            for entry in archive.infolist():
                name = Path(entry.filename)
                if name.suffix.lower() != ".vpx" or "__MACOSX" in name.parts or name.name.startswith("._"):
                    continue
                with archive.open(entry) as source:
                    yield entry.filename, entry.file_size, digest(source)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", nargs="+", type=Path, help="Files or directories of tables")
    parser.add_argument("--require-known", action="store_true", help="Fail if any VPX is missing from the catalog")
    args = parser.parse_args()
    catalog = {}
    for file in sorted(CATALOG.glob("*/*.json")):
        record = json.loads(file.read_text(encoding="utf-8"))
        key = record["sha256"]
        if key in catalog:
            raise ValueError(f"Duplicate VPX digest in {file}")
        catalog[key] = (record["size"], file.relative_to(ROOT).as_posix())
    found = set()
    for item in args.paths:
        if not item.exists():
            raise FileNotFoundError(item)
        for path in sorted(item.iterdir()) if item.is_dir() else [item]:
            if not path.is_file():
                continue
            for name, size, sha in identify(path):
                expected, profile = catalog.get(sha, (size, None))
                if size != expected:
                    raise ValueError(f"Incorrect catalog size for {name}")
                found.add(sha)
                print(json.dumps(dict(name=name, size=size, sha256=sha, profile=profile)))
    if not found:
        raise SystemExit("No tables found")
    if args.require_known and found.difference(catalog):
        raise SystemExit("Unrecognized editions found")


if __name__ == "__main__":
    main()
