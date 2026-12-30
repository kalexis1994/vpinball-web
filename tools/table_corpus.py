"""Exercise loose and zipped VPX and VPW files in separate, time-limited processes."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
from zipfile import BadZipFile, ZipFile


ROOT = Path(__file__).resolve().parents[1]
TABLE_SUFFIXES = (".vpx", ".vpb", ".vpw")

def fingerprint(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def rom_hashes(requests):
    # The Rust reader verifies an embedded ZIP before handing it to the board.
    return {name: source["embedded_sha256"] if isinstance(source, dict) else fingerprint(source)
            for name, source in requests.items() if source}


def regressions(previous, current):
    lost = []
    if previous["status"] == "passed" and current["status"] != "passed":
        lost.append("previously passed")
    for flag in ("firmware_live", "display_lit"):
        if previous.get(flag) and not current.get(flag):
            lost.append(flag)
    for key in ("audio_peak", "moved_meshes", "coil_bits"):
        if previous.get(key, 0) > 0 and current.get(key, 0) == 0:
            lost.append(key)
    before = set(previous.get("completed_part_handlers", []))
    after = set(current.get("completed_part_handlers", []))
    lost.extend(sorted(before - after))
    if previous.get("rom_hashes") != current.get("rom_hashes"):
        lost.append("ROM inputs changed")
    return lost


def build_probe(release):
    build = subprocess.run(
        ["cargo", "build", *(["--release"] if release else []), "--locked", "-p", "vpw-game", "--example", "corpus_probe",
         "--message-format=json-render-diagnostics"],
        cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True,
    )
    for line in build.stdout.splitlines():
        artifact = json.loads(line)
        if artifact.get("target", {}).get("name") == "corpus_probe" and artifact.get("executable"):
            return Path(artifact["executable"])
    raise RuntimeError("Cargo did not report the probe executable")


def candidates(roots):
    files = set()
    for root in roots:
        paths = root.rglob("*") if root.is_dir() else [root]
        files.update(p.resolve() for p in paths if p.suffix.lower() in (*TABLE_SUFFIXES, ".zip") and p.is_file())
    return sorted(files)


def run_probe(executable, path, args, contract):
    command = [executable, path, args.scripts, str(args.seconds), *args.roms]
    if args.physics_profile:
        command.extend(["--physics-profile", args.physics_profile])
    for name in contract.get("directed", {}):
        command.extend(["--exercise", name])
    if contract.get("scenario") == "circus_rotor":
        command.append("--circus-rotor")
    try:
        proc = subprocess.run(command, capture_output=True, text=True, encoding="utf-8",
                              errors="replace", timeout=args.timeout, stdin=subprocess.DEVNULL)
    except subprocess.TimeoutExpired as exc:
        return {"status": "failed", "error": "timeout", "diagnostic": (exc.stderr or b"")[-4096:].decode(errors="replace")}
    try:
        result = json.loads(proc.stdout.strip().splitlines()[-1])
        if result["status"] == "passed" and proc.returncode:
            raise ValueError("unexpected exit code")
    except (IndexError, KeyError, TypeError, ValueError):
        result = {"status": "failed", "error": f"probe exited with code {proc.returncode}"}
    if (result["status"] == "passed" and args.physics_profile
            and result.get("physics_profile") != args.physics_profile):
        result.update(status="failed", error="probe did not apply requested physics profile")
    if result["status"] != "passed":
        result["diagnostic"] = proc.stderr[-4096:].strip()
    return result


def scan(path, temporary, test):
    if path.suffix.lower() in TABLE_SUFFIXES:
        test(path, str(path))
        return
    with ZipFile(path) as archive:
        for entry in archive.infolist():
            if entry.is_dir() or not entry.filename.lower().endswith(TABLE_SUFFIXES):
                continue
            label = f"{path}!{entry.filename}"
            try:
                # Only one file on disk at once, independent of member names.
                candidate = temporary.with_suffix(Path(entry.filename).suffix.lower())
                with archive.open(entry) as src, candidate.open("wb") as dest:
                    shutil.copyfileobj(src, dest, length=1024 * 1024)
                test(candidate, label)
                candidate.unlink()
            except (OSError, BadZipFile, RuntimeError, NotImplementedError) as exc:
                test(None, label, str(exc))


def unmet_expectations(contract, row):
    missing = sorted(set(contract["handlers"]) - set(row["completed_part_handlers"]))
    missing.extend(key for key in contract["outputs"] if not row[key])
    if contract.get("set") != row.get("loaded_set"):
        missing.append("expected ROM set")
    for part, check in contract.get("directed", {}).items():
        attempts = row.get("directed", {}).get(part, [])
        if not any(set(check["handlers"]) <= set(shot["handlers"])
                   and ("switch" not in check or check["switch"] in shot["closed"])
                   for shot in attempts):
            missing.append(f"{part} did not produce expected events and switches in one shot")
    switch = contract.get("start_switch")
    if switch is not None and switch not in row.get("start_switches", []):
        missing.append(f"Start did not close switch {switch}")
    return missing


def browser_run(table, rom, scripts, loaded_set):
    env = dict(os.environ, VPW_TABLE=str(table.resolve()))
    if isinstance(rom, dict):
        env.pop("VPW_ROM", None)
        env["VPW_EMBEDDED_SET"] = loaded_set
    else:
        env.pop("VPW_EMBEDDED_SET", None)
        env["VPW_ROM"] = str(Path(rom).resolve())
    if scripts.resolve() != (ROOT / "web/src/scripts").resolve():
        env["VPW_TEST_SCRIPTS"] = str(scripts.resolve())
    else:
        env.pop("VPW_TEST_SCRIPTS", None)
    run = subprocess.run(
        ["node", "node_modules/@playwright/test/cli.js", "test", "tests/rom-game.spec.ts", "--workers=1"],
        cwd=ROOT / "web", env=env, capture_output=True, text=True, encoding="utf-8", errors="replace",
    )
    if run.returncode:
        return {"status": "failed", "diagnostic": (run.stdout + run.stderr)[-6000:]}
    return {"status": "passed"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("roots", nargs="+", type=Path, help="VPX, VPW, ZIP or directory to scan recursively")
    parser.add_argument("--roms", action="append", type=Path, default=[], help="ROM directory, repeatable")
    parser.add_argument("--scripts", type=Path, default=ROOT / "web/src/scripts")
    parser.add_argument("--seconds", type=int, default=12, help="gameplay before targeted shots (minimum 8)")
    parser.add_argument("--timeout", type=int, default=120, help="wall-clock seconds per probe")
    parser.add_argument("--report", type=Path, default=ROOT / "target/table-corpus.json")
    parser.add_argument("--baseline", type=Path, help="compare with an earlier report for the same corpus and duration")
    parser.add_argument("--browser", action="store_true", help="also import and play each running ROM pair in Chromium")
    parser.add_argument("--release", action="store_true", help="use the Cargo release profile")
    parser.add_argument("--physics-profile", choices=("10.8", "10.9"),
                        help="override the native probe's physics without changing the VPX or its contracts")
    args = parser.parse_args()
    if args.physics_profile and args.browser:
        parser.error("the browser always uses the profile stored in the table, run the override separately")
    for path in args.roots:
        if not path.exists():
            parser.error(f"missing input: {path}")
    for path in [args.scripts, *args.roms]:
        if not path.is_dir():
            parser.error(f"missing directory: {path}")
    if args.seconds < 8 or args.timeout < 1:
        parser.error("--seconds must be at least 8 and --timeout must be positive")
    if args.report.suffix.lower() != ".json":
        parser.error("--report must be a JSON file")
    baseline = {}
    if args.baseline:
        if args.baseline.resolve() == args.report.resolve():
            parser.error("use separate paths for the baseline and new report")
        reference = json.loads(args.baseline.read_text(encoding="utf-8"))
        if reference["seconds"] != args.seconds:
            parser.error("baseline and run must use the same --seconds")
        baseline = {r["sha256"]: r for r in reference["tables"] if "sha256" in r}
    executable = build_probe(args.release)
    expectations = json.loads((ROOT / "tools/table_expectations.json").read_text(encoding="utf-8"))
    wpc_manifest = ROOT / "crates/vpw-wpc/tests/data/rom_sets.tsv"
    unsupported_wpc = {line.split("\t")[0] for line in wpc_manifest.read_text().splitlines() if not line.startswith("#")} - {"t2_l8"}
    rows = []
    by_digest = {}

    def test(path, source, error=None):
        if error:
            row = {"status": "failed", "error": error, "sources": [source]}
        else:
            digest = fingerprint(path)
            if digest in by_digest:
                by_digest[digest]["sources"].append(source)
                return
            print(f"Testing {source}", flush=True)
            contract = expectations.get(digest, {})
            row = run_probe(executable, path, args, contract)
            row.update(sha256=digest, sources=[source])
            requests = row.get("rom_requests", {})
            row["rom_hashes"] = rom_hashes(requests)
            if row.get("firmware_live"):
                row["firmware"] = "running"
                if args.browser:
                    row["browser"] = browser_run(path, requests[row["loaded_set"]], args.scripts, row["loaded_set"])
                    if row["browser"]["status"] == "failed":
                        row["status"] = "failed"
            elif any(name.lower() in unsupported_wpc for name in requests):
                row["firmware"] = "unsupported_wpc"
            elif requests and not any(requests.values()):
                row["firmware"] = "missing"
            elif row.get("rom_file") or requests:
                row["firmware"] = "not_running"
            elif row.get("rom_required") is False:
                row["firmware"] = "not_required"
            else:
                row["firmware"] = "unverified"
            if contract and "parts" in row and row["firmware"] != "missing":
                missing = unmet_expectations(contract, row)
                row["unmet_expectations"] = missing
                if missing:
                    row["status"] = "failed"
            if digest in baseline:
                row["regressions"] = regressions(baseline[digest], row)
                if row["regressions"]:
                    row["status"] = "failed"
            by_digest[digest] = row
        rows.append(row)
        details = [row.get("firmware"), row.get("error")]
        for key in ("errors", "unmet_expectations", "regressions"):
            details.extend(row.get(key, [])[:2])
        if "browser" in row:
            details.append(f'browser {row["browser"]["status"]}')
        print("  " + " | ".join(filter(None, [row["status"], *details])), flush=True)

    with tempfile.TemporaryDirectory(prefix="vpw-corpus-") as directory:
        for path in candidates(args.roots):
            try:
                scan(path, Path(directory) / "table.vpx", test)
            except (OSError, BadZipFile, RuntimeError, NotImplementedError) as exc:
                test(None, str(path), str(exc))
    for missing in sorted(baseline.keys() - by_digest.keys()):
        test(None, baseline[missing]["sources"][0], f"baseline table missing: {missing}")
    counts = {status: sum(r["status"] == status for r in rows)
              for status in ("passed", "incomplete", "failed")}
    args.report.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=args.report.parent,
                                     suffix=".tmp", delete=False) as output:
        json.dump({"seconds": args.seconds, "timeout": args.timeout, "counts": counts,
                   "tables": rows}, output, ensure_ascii=False, indent=2)
    Path(output.name).replace(args.report)
    print(f"{counts} -> {args.report}")
    return 0 if rows and counts["passed"] == len(rows) else 1


if __name__ == "__main__":
    raise SystemExit(main())
