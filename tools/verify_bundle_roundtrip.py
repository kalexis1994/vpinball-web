"""Exercise native VPB packaging, extraction and table loading on local copies."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile


def run(*command):
    result = subprocess.run(command, capture_output=True, text=True, encoding="utf-8")
    if result.returncode:
        raise RuntimeError(result.stderr or f"{command[0]} exited with {result.returncode}")
    return result.stdout


def compare(source, restored):
    digest = hashlib.sha256()
    with source.open("rb") as original, restored.open("rb") as recovered:
        while chunk := original.read(1024 * 1024):
            if chunk != recovered.read(len(chunk)):
                raise ValueError(f"Different bytes in {source.name}")
            digest.update(chunk)
        if recovered.read(1):
            raise ValueError(f"Trailing bytes in {source.name}")
    return digest.hexdigest()


def verify(args, source, folder):
    if source.suffix.lower() in (".vpw", ".vpb"):
        manifest = json.loads(run(args.tool, "list", source))
        run(args.tool, "unpack", source, folder / "original")
        key = "path" if "firmware" in manifest else "name"
        originals = [folder / "original" / item[key] for item in manifest["files"]]
        hashes = {item[key]: item["sha256"] for item in manifest["files"]}
        firmware = manifest.get("firmware", {}).get("set", manifest.get("rom_set"))
    else:
        originals = [source]
        rom = args.rom.get(source.name)
        firmware = rom.stem if rom else None
        if rom:
            originals.append(rom)
        originals.extend(path for path in source.parent.iterdir()
                         if path.stem == source.stem and path.suffix.lower() == ".directb2s")
        hashes = {}

    bundle = folder / "table.vpb"
    restored = folder / "restored"
    command = [args.tool, "pack", originals[0], bundle]
    for asset in originals[1:]:
        command.extend(["--rom-zip" if asset.suffix.lower() == ".zip" else "--asset", asset])
    run(*command)
    index = json.loads(run(args.tool, "list", bundle))
    expected = {"status": "embedded", "set": firmware} if firmware else {"status": "undeclared"}
    if index["firmware"] != expected:
        raise ValueError("Firmware selection changed")
    run(args.tool, "verify", bundle)
    run(args.tool, "unpack", bundle, restored)
    entries = {item["path"]: item for item in index["files"]}
    if set(entries) != {p.name for p in originals} or set(entries) != {p.name for p in restored.iterdir()}:
        raise ValueError("File inventory changed")
    for path in originals:
        digest = compare(path, restored / path.name)
        entry = entries[path.name]
        if (digest != entry["sha256"] or hashes.get(path.name, digest) != digest
                or entry["original_size"] != path.stat().st_size):
            raise ValueError(f"Digest or size changed for {path.name}")

    summary = run(args.dump, bundle)
    selected = next((line.split()[1:] for line in summary.splitlines()
                     if line.strip().startswith("ROM ")), [])
    if (firmware and selected[:1] != [firmware]) or (not firmware and selected != ["not", "needed"]):
        raise ValueError(f"Unexpected player ROM selection\n{summary}")
    return dict(source=source.name, bundle_bytes=bundle.stat().st_size, **index)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tables", type=Path)
    parser.add_argument("--rom", action="append", nargs=2, default=[], metavar=("VPX_NAME", "ZIP"))
    parser.add_argument("--tool", type=Path, default=Path("target/debug/vpw-package"))
    parser.add_argument("--dump", type=Path, default=Path("target/debug/examples/dump"))
    parser.add_argument("--report", type=Path, required=True)
    args = parser.parse_args()
    args.rom = {name: Path(path) for name, path in args.rom}
    tables = sorted(p for p in args.tables.iterdir() if p.suffix.lower() in (".vpw", ".vpx", ".vpb"))
    if not tables or args.rom.keys() - {p.name for p in tables if p.suffix.lower() == ".vpx"}:
        parser.error("Check the table directory and VPX names")
    failures = 0
    args.report.parent.mkdir(parents=True, exist_ok=True)
    with args.report.open("x", encoding="utf-8") as report:
        for table in tables:
            try:
                with tempfile.TemporaryDirectory(dir=args.report.parent, prefix="vpb-") as folder:
                    result = verify(args, table, Path(folder))
            except (OSError, RuntimeError, ValueError) as error:
                failures += 1
                result = dict(source=table.name, error=str(error))
            print(json.dumps(result), file=report, flush=True)
            print(table.name, result.get("error", "matched"), flush=True)
    print(f"{len(tables)} tables, {failures} failures")
    return int(failures > 0)


if __name__ == "__main__":
    raise SystemExit(main())
