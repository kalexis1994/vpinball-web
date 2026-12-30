"""Summarize browser frame captures and compare matching runs, including fixed renders."""
import argparse
import csv
import json
import math
from pathlib import Path
from statistics import fmean

SCRIPT_PHASES = ("events", "tickTimers", "gameSync", "animation", "frameTimers")


def percentile(values, fraction):
    ordered = sorted(values)
    return ordered[math.ceil(fraction * len(ordered)) - 1]


def summarize(trace):
    frames = trace["frames"]
    times = [frame["now"] for frame in frames if frame["presented"]]
    if trace["overflow"] or len(times) < 2:
        raise ValueError("Truncated or empty frame capture")
    intervals = [end - start for start, end in zip(times, times[1:])]
    if min(intervals) <= 0:
        raise ValueError("Presentation timestamps must increase")
    first, last = trace["before"], trace["after"]
    for state in (first, last):
        if not state["romRunning"] or state["qualityTier"]:
            raise ValueError("The ROM must be running at full resolution")
    fields = ("romName", "physicsProfile", "sceneWidth", "sceneHeight", "msaa", "transient")
    if any(first[key] != last[key] for key in fields):
        raise ValueError("Configuration changed during capture")
    moving = [frame["movingY"] for frame in frames if frame["movingY"] is not None]
    travel = max(moving) - min(moving) if moving else 0
    if trace["phase"] == "launch" and (len(moving) < 10 or travel < 500):
        raise ValueError("Insufficient ball travel")
    gpu = [frame["gpu"] for frame in frames if frame["gpu"] is not None]
    cpu = [f["step"] + f["sync"] + f["render"] for f in frames]
    ticks = sum(f["ticks"] for f in frames[1:])
    elapsed = frames[-1]["now"] - frames[0]["now"]
    row = {
        "table": trace["name"], "phase": trace["phase"], "revision": trace["revision"],
        "bundle": trace["bundle"], "browser": trace["browser"],
        **{key: last[key] for key in fields},
        "attempt": trace["attempt"], "travel": travel, "movingPct": 100 * len(moving) / len(frames),
        "frames": len(times), "skipped": len(frames) - len(times), "gpuSamples": len(gpu),
        "fps": 1000 / fmean(intervals), "ticksPerSecond": ticks * 1000 / elapsed,
        "meanMs": fmean(intervals), "p50Ms": percentile(intervals, .5),
        "p95Ms": percentile(intervals, .95), "p99Ms": percentile(intervals, .99),
        "worstMs": max(intervals),
        "over60HzPct": 100 * sum(ms > 1000 / 60 + .1 for ms in intervals) / len(intervals),
        "cpuMs": fmean(cpu), "cpuP95Ms": percentile(cpu, .95),
        "physicsMs": fmean(f["physics"] for f in frames),
        "boardMs": fmean(f["board"] for f in frames),
        "otherStepMs": fmean(f["step"] - f["physics"] - f["board"] for f in frames),
        "syncMs": fmean(f["sync"] for f in frames),
        "renderCpuMs": fmean(f["render"] for f in frames),
        "gpuMs": fmean(g["total"] for g in gpu) if gpu else None,
        "gpuP95Ms": percentile([g["total"] for g in gpu], .95) if gpu else None,
        "sceneMs": fmean(g["scene"] for g in gpu) if gpu else None,
        "reflectionMs": fmean(g["reflection"] for g in gpu) if gpu else None,
        "postMs": fmean(g["post"] for g in gpu) if gpu else None,
    }
    if any(key in frames[0] for key in SCRIPT_PHASES):
        for key in SCRIPT_PHASES:
            row[key + "Ms"] = fmean(frame[key] for frame in frames)
        row["scriptPhasesMs"] = sum(row[key + "Ms"] for key in SCRIPT_PHASES)
    return row


def read_run(directory):
    rows = {}
    for path in sorted(directory.glob("*.json")):
        if path.name.endswith(".shaders.json"):
            continue
        trace = json.loads(path.read_text(encoding="utf-8"))
        row = summarize(trace)
        if rows and row.keys() != next(iter(rows.values())).keys():
            raise ValueError("Mixed capture formats in the same run")
        rows[(row["table"], row["phase"])] = row
    if not rows or {phase for _, phase in rows} != {"attract", "launch"}:
        raise ValueError("Need both attract and launch captures")
    for table, _ in rows:
        if (table, "launch") not in rows or (table, "attract") not in rows:
            raise ValueError(f"Incomplete run for {table}")
    return rows


def compare(row, previous):
    for key in ("bundle", "browser", "romName", "sceneWidth", "sceneHeight", "msaa",
                "physicsProfile", "transient", "phase"):
        if row[key] != previous[key]:
            raise ValueError(f"Incompatible {key} for {row['table']}")
    if "scriptPhasesMs" in row and "scriptPhasesMs" in previous:
        for phase in (*SCRIPT_PHASES, "scriptPhases"):
            key = phase + "Ms"
            row[key + "Delta"] = row[key] - previous[key]
    for key in ("meanMs", "p95Ms", "p99Ms", "cpuMs", "physicsMs", "boardMs",
                "otherStepMs", "syncMs", "renderCpuMs", "gpuMs", "sceneMs", "reflectionMs", "postMs"):
        row[key + "Delta"] = (row[key] - previous[key]
                             if None not in (row[key], previous[key]) else None)
    row["movingPctDelta"] = row["movingPct"] - previous["movingPct"]
    row["attemptChanged"] = row["attempt"] != previous["attempt"]


def verify_reference(directory, baseline, tables):
    from PIL import Image, ImageChops
    changed = []
    for table in sorted(tables):
        for position in (0, 12, 38):
            name = f"{table}.{position}.png"
            with Image.open(directory / "reference" / name) as current, Image.open(
                    baseline / "reference" / name) as reference:
                if current.size != reference.size or current.mode != reference.mode:
                    raise ValueError(f"Image format changed for {name}")
                difference = ImageChops.difference(current, reference)
                peak = max(high for _, high in difference.getextrema())
                if peak:
                    changed.append(f"{name} (max channel error {peak})")
    if changed:
        raise ValueError("Fixed renders changed\n" + "\n".join(changed))


def read_replay(path):
    lines = path.read_text(encoding="utf-8").splitlines()
    if not any(line.split() == ["board", "running", "true"] for line in lines):
        raise ValueError(f"No active ROM in {path}")
    if not lines or not lines[-1].startswith("survived "):
        raise ValueError(f"Incomplete replay in {path}")
    seconds = int(lines[-1].split()[1].removesuffix("s"))
    records = [line.split()[1:] for line in lines if line.startswith("trace ")]
    if not records or len(records) != seconds * 1000 // 17:
        raise ValueError(f"Missing replay frames in {path}")
    for frame, record in enumerate(records, 1):
        if len(record) != 5 or int(record[0]) != frame * 17:
            raise ValueError(f"Malformed replay frame {frame} in {path}")
    return records


def verify_replays(directory, baseline, tables):
    count = 0
    for table in sorted(tables):
        name = f"{table}.trace"
        before, after = read_replay(baseline / name), read_replay(directory / name)
        if len(before) != len(after):
            raise ValueError(f"Replay lengths differ for {table}")
        for old, new in zip(before, after):
            if old != new:
                fields = ("tick", "handlers", "timers", "balls", "visuals")
                changed = [label for label, a, b in zip(fields, old, new) if a != b]
                raise ValueError(f"{table} changed {changed} at tick {old[0]}")
        count += len(before)
    return count


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--check-images", action="store_true")
    parser.add_argument("--check-replays", action="store_true")
    args = parser.parse_args()
    if (args.check_images or args.check_replays) and not args.baseline:
        parser.error("Reference checks require --baseline")
    rows = read_run(args.directory)
    if args.baseline:
        previous = read_run(args.baseline)
        if rows.keys() != previous.keys():
            raise ValueError("Table sets differ")
        for key, row in rows.items():
            compare(row, previous[key])
        from frame_charts import chart_report
        chart_report(args.directory, args.baseline, rows, previous)
    with (args.directory / "summary.csv").open("w", newline="", encoding="utf-8") as file:
        writer = csv.DictWriter(file, fieldnames=list(next(iter(rows.values()))))
        writer.writeheader()
        for row in rows.values():
            writer.writerow({k: round(v, 5) if isinstance(v, float) else v for k, v in row.items()})
            print(f"{row['romName']:12} {row['phase']:8} {row['fps']:6.1f} fps  "
                  f"{row['meanMs']:6.2f} ms  p95 {row['p95Ms']:6.2f}  p99 {row['p99Ms']:6.2f}")
    tables = {table for table, _ in rows}
    if args.check_replays:
        count = verify_replays(args.directory, args.baseline, tables)
        print(f"All {count} replay samples matched.")
    if args.check_images:
        verify_reference(args.directory, args.baseline, tables)
        print("All fixed renders matched pixel for pixel.")


if __name__ == "__main__":
    main()
