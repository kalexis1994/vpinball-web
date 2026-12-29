"""Run independent seeded VPX or VPW sessions at full CPU speed, without a display.

All supported sets use Rust by default. On x64 Windows VPW_PINMAME_DLL
selects the optional PinMAME reference for comparisons. See tools/autoplay.md.
"""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import subprocess
import tempfile
import time
from zipfile import BadZipFile

import table_corpus as corpus


def session(executable, path, args, seed):
    command = [executable, path, args.scripts, str(args.seconds), *args.roms,
               "--autoplay", str(seed)]
    if args.physics_profile:
        command.extend(["--physics-profile", args.physics_profile])
    try:
        proc = subprocess.run(command, capture_output=True, text=True, encoding="utf-8",
                              errors="replace", timeout=args.timeout, stdin=subprocess.DEVNULL)
        row = json.loads(proc.stdout.strip().splitlines()[-1])
        if row["status"] in ("completed", "unverified"):
            if (proc.returncode or row["seed"] != seed or
                    args.physics_profile and row["physics_profile"] != args.physics_profile):
                raise ValueError("wrong seed, profile or exit status")
        row["rom_hashes"] = corpus.rom_hashes(row.get("rom_requests", {}))
        return row
    except subprocess.TimeoutExpired:
        return {"status": "failed", "error": "wall-clock timeout"}
    except (ValueError, KeyError, IndexError, TypeError) as exc:
        return {"status": "failed", "error": str(exc), "diagnostic": proc.stderr[-1200:]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("roots", nargs="+", type=Path, help="VPX, VPW, ZIP or directory")
    parser.add_argument("--roms", action="append", type=Path, default=[],
                        help="external ROM directory for tables without embedded firmware")
    parser.add_argument("--scripts", type=Path, default=corpus.ROOT / "web/src/scripts")
    parser.add_argument("--runs", type=int, default=1, help="sessions per unique table")
    parser.add_argument("--seed", type=int, default=1, help="first input sequence")
    parser.add_argument("--workers", type=int, default=1, help="simultaneous game processes")
    parser.add_argument("--seconds", type=int, default=240, help="simulation limit per game")
    parser.add_argument("--timeout", type=int, default=300, help="wall-clock seconds per process")
    parser.add_argument("--require-completed", action="store_true",
                        help="fail the batch if any game lacks a confirmed Game Over")
    parser.add_argument("--physics-profile", choices=("10.8", "10.9"))
    parser.add_argument("--report", type=Path, default=corpus.ROOT / "target/autoplay.jsonl")
    args = parser.parse_args()
    if (min(args.runs, args.workers, args.seconds, args.timeout) < 1 or
            args.seed < 0 or args.seed + args.runs > 2**64 or args.seconds > 4_294_960):
        parser.error("invalid duration, seed range, worker count or run count")
    if args.report.suffix != ".jsonl":
        parser.error("the report must have a .jsonl extension")
    if not all(p.is_dir() for p in [args.scripts, *args.roms]) or not all(p.exists() for p in args.roots):
        parser.error("check table, scripts and ROM paths")
    paths = corpus.candidates(args.roots)
    if not paths:
        parser.error("no table or ZIP files found")
    executable = corpus.build_probe(True)
    counts = Counter()
    seen = set()
    simulated = 0
    args.report.parent.mkdir(parents=True, exist_ok=True)
    start = time.monotonic()
    with (args.report.open("w", encoding="utf-8") as out,
          tempfile.TemporaryDirectory(prefix="vpw-autoplay-") as tmp,
          ThreadPoolExecutor(max_workers=args.workers) as pool):
        def record(row):
            nonlocal simulated
            simulated += row.get("ticks", 0) / 1000
            counts[row["status"]] += 1
            print(json.dumps(row, ensure_ascii=False), file=out, flush=True)
            state = row.get("game_state") or {}
            progress = []
            if state.get("started_ms") is not None:
                progress = ["score", state["score"],
                            "ball", f"{state['current_ball']}/{state['balls_per_game']}",
                            "remaining", state["remaining"]]
                if state["extra_balls"] is not None:
                    progress.extend(["extra", state["extra_balls"]])
            print(row["status"], row.get("loaded_set") or row["source"],
                  "seed", row.get("seed"), "ticks", row.get("ticks"),
                  *progress, row.get("audio_error") or row.get("error", ""), flush=True)

        def test(path, source, error=None):
            if error:
                record({"status": "failed", "source": source, "error": error})
                return
            digest = corpus.fingerprint(path)
            if digest in seen:
                return
            seen.add(digest)
            seeds = range(args.seed, args.seed + args.runs)
            # Finish all workers before scan reuses the temporary VPX.
            for seed, row in zip(seeds, pool.map(lambda s: session(executable, path, args, s), seeds)):
                row.update(source=source, sha256=digest, seed=seed, limit_seconds=args.seconds)
                record(row)

        for path in paths:
            try:
                corpus.scan(path, Path(tmp) / "table.vpx", test)
            except (BadZipFile, OSError, RuntimeError, NotImplementedError) as exc:
                test(None, str(path), str(exc))
    elapsed = time.monotonic() - start
    throughput = f"{simulated / elapsed:.2f}x aggregate" if elapsed > 0 else "below timer resolution"
    print(f"{dict(counts)} | {simulated:.1f}s simulated in {elapsed:.1f}s "
          f"({throughput}) -> {args.report}")
    if args.require_completed and counts["unverified"]:
        return 1
    return 0 if seen and not counts["failed"] and not counts["timeout"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
