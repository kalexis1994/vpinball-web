"""Compare original and VPW-restored tables with the same Rust autoplay inputs."""

import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
import json
from pathlib import Path
import subprocess
import tempfile

import autoplay
import table_corpus as corpus


def replay(probe, table, args, seed):
    row = autoplay.session(probe, table, args, seed)
    row.update(source=table.name, sha256=corpus.fingerprint(table), seed=seed)
    return row


def check_inputs(row, table_hash):
    if row["sha256"] != table_hash:
        raise ValueError("original table changed since baseline")
    if row.get("loaded_set"):
        if row["status"] != "completed" or row["loaded_set"] not in row["rom_hashes"]:
            raise ValueError("incomplete original ROM session")
    elif (row["status"] != "unverified" or row.get("rom_requests")
          or not row.get("motion_ticks")):
        raise ValueError("missing ROM or inactive original session")
    if row.get("errors"):
        raise ValueError(f"original script errors: {row['errors']}")


def round_trip(tool, table, rom, folder):
    backglass = table.with_suffix(".directb2s")
    assets = [backglass] if backglass.is_file() else []
    package = folder / "table.vpw"
    restored = folder / "restored"

    def run(*command):
        return subprocess.run([tool, *command], capture_output=True, text=True,
                              encoding="utf-8", check=True).stdout

    options = ["--rom", rom] if rom else []
    for asset in assets:
        options.extend(["--asset", asset])
    run("pack", table, package, *options)
    manifest = json.loads(run("list", package))
    run("verify", package)
    run("unpack", package, restored)
    sources = [table, *assets]
    if manifest["rom_set"] != rom or set(restored.iterdir()) != {restored / p.name for p in sources}:
        raise ValueError("restored inventory or ROM reference changed")
    for source, entry in zip(sources, manifest["files"], strict=True):
        recovered = restored / source.name
        if (entry["name"] != source.name or source.stat().st_size != entry["original_size"]
                or corpus.fingerprint(source) != entry["sha256"]
                or corpus.fingerprint(recovered) != entry["sha256"]):
            raise ValueError(f"content mismatch for {source.name}")
    return restored / table.name, manifest, package.stat().st_size


def compare_table(table, probe, args, baseline):
    table_hash = corpus.fingerprint(table)
    originals = []
    for seed in args.seeds:
        row = (baseline[table.name, seed] if baseline is not None
               else replay(probe, table, args, seed))
        check_inputs(row, table_hash)
        originals.append(row)
    rom = originals[0].get("loaded_set")
    if any(row.get("loaded_set") != rom for row in originals):
        raise ValueError("inconsistent ROM across seeds")
    results = []
    with tempfile.TemporaryDirectory(dir=args.report.parent, prefix="vpw-") as temporary:
        restored, manifest, size = round_trip(args.tool, table, rom, Path(temporary))
        for original in originals:
            current = replay(probe, restored, args, original["seed"])
            fields = (original.keys() | current.keys()) - {"wall_seconds", "load_seconds"}
            differences = sorted(key for key in fields if key not in original or key not in current
                                 or original[key] != current[key])
            results.append({"original": original, "restored": current, "differences": differences})
    return dict(source=table.name, manifest=manifest, package_bytes=size, sessions=results)


def load_baseline(path, seconds):
    rows = {}
    with path.open(encoding="utf-8") as stream:
        for row in map(json.loads, stream):
            # autoplay.py records absolute paths and the simulation limit.
            row["source"] = Path(row["source"]).name
            key = row["source"], row["seed"]
            if key in rows or row.pop("limit_seconds", seconds) != seconds:
                raise ValueError(f"duplicate or incompatible baseline for {key}")
            rows[key] = row
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tables", type=Path)
    parser.add_argument("--roms", action="append", type=Path, required=True)
    parser.add_argument("--scripts", type=Path, default=corpus.ROOT / "web/src/scripts")
    parser.add_argument("--tool", type=Path, default=corpus.ROOT / "target/release/vpw-package")
    parser.add_argument("--seeds", type=int, nargs="+", default=[1, 3])
    parser.add_argument("--workers", type=int, default=2)
    parser.add_argument("--seconds", type=int, default=240)
    parser.add_argument("--timeout", type=int, default=420)
    parser.add_argument("--baseline", type=Path, help="optional original JSONL indexed by filename and seed")
    parser.add_argument("--report", type=Path, default=corpus.ROOT / "target/package-corpus.jsonl")
    parser.set_defaults(physics_profile=None)
    args = parser.parse_args()
    if (min(args.workers, args.timeout, args.seconds) < 1 or args.seconds > 4_294_960
            or min(args.seeds) < 0 or max(args.seeds) >= 2**64
            or len(set(args.seeds)) != len(args.seeds)):
        parser.error("invalid duration, worker count or seed selection")
    tables = sorted(p for p in args.tables.glob("*") if p.suffix.lower() == ".vpx" and p.is_file())
    if not tables or not all(p.is_dir() for p in [args.scripts, *args.roms]):
        parser.error("check the VPX, ROM and scripts directories")
    if args.report.suffix != ".jsonl" or args.report.exists():
        parser.error("specify a new JSONL report path")
    baseline = load_baseline(args.baseline, args.seconds) if args.baseline else None
    probe = corpus.build_probe(True)
    args.report.parent.mkdir(parents=True, exist_ok=True)
    failures = 0
    with args.report.open("x", encoding="utf-8") as report, ThreadPoolExecutor(args.workers) as pool:
        jobs = {pool.submit(compare_table, table, probe, args, baseline): table for table in tables}
        for job in as_completed(jobs):
            try:
                result = job.result()
                issues = sorted({key for row in result["sessions"] for key in row["differences"]})
            except Exception as error:
                detail = getattr(error, "stderr", None) or str(error)
                result = dict(source=jobs[job].name, error=detail)
                issues = [detail]
            failures += bool(issues)
            print(result["source"], issues or "matched", flush=True)
            print(json.dumps(result), file=report, flush=True)
    print(f"{len(tables)} tables, {failures} mismatches or errors")
    return int(failures > 0)


if __name__ == "__main__":
    raise SystemExit(main())
