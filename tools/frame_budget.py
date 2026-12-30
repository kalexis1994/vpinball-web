"""Summarize browser frame captures and compare matching runs, including fixed renders."""
import argparse
import csv
import json
import math
from pathlib import Path
from statistics import fmean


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
    return row


def read_run(directory):
    rows = {}
    for path in sorted(directory.glob("*.json")):
        trace = json.loads(path.read_text(encoding="utf-8"))
        row = summarize(trace)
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--check-images", action="store_true")
    args = parser.parse_args()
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
    if args.check_images:
        if not args.baseline:
            parser.error("--check-images requires --baseline")
        verify_reference(args.directory, args.baseline, {table for table, _ in rows})
        print("All fixed renders matched pixel for pixel.")


if __name__ == "__main__":
    main()
