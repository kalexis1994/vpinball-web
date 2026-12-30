"""Run paired native renders in alternating order and check every RGBA channel."""
import argparse
import csv
import os
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory

from frame_budget import verify_reference


def measure(directory, table, frames, mode, round_number):
    output = directory / mode
    output.mkdir(parents=True, exist_ok=True)
    executable = directory / ("renderbench.exe" if os.name == "nt" else "renderbench")
    env = os.environ.copy()
    for key in ("VPW_BAKE", "VPW_ENV", "VPW_LIGHTS", "VPW_LIT"):
        env.pop(key, None)
    if mode == "all-lit":
        env["VPW_LIT"] = "1"
    suffix = "" if round_number == 1 else f".{round_number}"
    log = output / (table.stem + suffix + ".log")
    # An older executable may silently ignore VPW_REFERENCE_DIR. Never
    # accept a leftover image from a previous round as a new render.
    with TemporaryDirectory(dir=output) as scratch:
        env["VPW_REFERENCE_DIR"] = scratch
        with log.open("wb") as stream:
            result = subprocess.run([executable.resolve(), table, str(frames)],
                                    env=env, stdout=stream, stderr=subprocess.STDOUT)
        text = log.read_text(encoding="utf-8", errors="replace")
        timing = re.search(r"->\s+([\d.]+) ms/frame", text)
        adapter = re.search(r"adapter: (.+)", text)
        msaa = re.search(r"offscreen MSAA (\d+)x", text)
        images = [Path(scratch) / f"{table.stem}.{n}.png" for n in (0, 12, 38)]
        if (result.returncode or not timing or not adapter or not msaa
                or not all(path.is_file() for path in images)):
            raise RuntimeError(f"Invalid renderbench run. See {log}")
        references = output / "reference"
        references.mkdir(exist_ok=True)
        for image in images:
            image.replace(references / image.name)
    return float(timing[1]), adapter[1], msaa[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--frames", type=int, default=300)
    parser.add_argument("--round", dest="round_number", type=int, default=1,
                        help="Reverse build order on even rounds and keep a separate CSV")
    parser.add_argument("--lights", choices=["authored", "all-lit"])
    args = parser.parse_args()
    tables = [Path(p) for p in os.getenv("VPW_FRAME_TABLES", "").split("|") if p]
    if not tables or len({t.stem for t in tables}) != len(tables):
        parser.error("Set VPW_FRAME_TABLES to distinct table paths separated by |")
    if args.baseline.resolve() == args.candidate.resolve() or min(args.frames, args.round_number) < 1:
        parser.error("Use distinct build directories and positive frame and round numbers")
    builds = (args.baseline, args.candidate)
    filename = "native.csv" if args.round_number == 1 else f"native.{args.round_number}.csv"
    with (args.candidate / filename).open("w", newline="", encoding="utf-8") as stream:
        writer = csv.writer(stream)
        writer.writerow(["table", "lights", "adapter", "frames", "beforeMs", "afterMs", "deltaMs"])
        for mode in ("authored", "all-lit"):
            if args.lights and mode != args.lights:
                continue
            for index, table in enumerate(tables):
                reverse = (index + (mode == "all-lit") + args.round_number - 1) % 2
                order = builds[::-1] if reverse else builds
                pair = {d: measure(d, table, args.frames, mode, args.round_number) for d in order}
                (before, adapter, samples), (after, current, current_samples) = (pair[d] for d in builds)
                if adapter != current or samples != current_samples:
                    raise ValueError(f"Adapter or MSAA changed for {table.name}")
                verify_reference(args.candidate / mode, args.baseline / mode, [table.stem])
                writer.writerow([table.stem, mode, adapter, args.frames, before, after,
                                 round(after - before, 3)])
                stream.flush()
                print(f"{mode} {table.stem} {before:.3f} -> {after:.3f} ms, 3 images matched",
                      flush=True)


if __name__ == "__main__":
    main()
