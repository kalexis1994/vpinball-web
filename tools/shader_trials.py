"""Summarize interleaved renderbench trials without pooling unrelated scenes."""
import argparse
import csv
import math
from pathlib import Path
from statistics import median
import sys


def summarize_trials(path, baseline):
    trials = {}
    with path.open(encoding="utf-8-sig", newline="") as source:
        for row in csv.DictReader(source):
            variant = row["variant"]
            index = int(row["round"])
            scene, wall = float(row["sceneMs"]), float(row["wallMs"])
            if int(row["samples"]) < 1 or not all(math.isfinite(x) and x > 0 for x in (scene, wall)):
                raise ValueError(f"Invalid timings in {path} for {variant}, round {index}")
            rounds = trials.setdefault(variant, {})
            if index in rounds:
                raise ValueError(f"Duplicate {variant}, round {index} in {path}")
            rounds[index] = (scene, wall)

    if len(trials) < 2 or baseline not in trials:
        raise ValueError(f"Expected {baseline} and another variant in {path}")
    reference = trials[baseline]
    expected = set(range(len(reference)))
    if any(rounds.keys() != expected for rounds in trials.values()):
        raise ValueError(f"Incomplete rounds in {path}")
    for variant, rounds in sorted(trials.items()):
        # Pair before taking the median. A clock change can affect several
        # variants in the same round, including both copies of the control.
        deltas = [scene - reference[index][0] for index, (scene, _) in rounds.items()]
        yield {
            "trial": path.stem,
            "variant": variant,
            "rounds": len(rounds),
            "sceneMs": round(median(scene for scene, _ in rounds.values()), 6),
            "pairedDeltaMs": round(median(deltas), 6),
            "fasterRounds": sum(delta < 0 for delta in deltas),
            "wallMs": round(median(wall for _, wall in rounds.values()), 6),
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", nargs="+", type=Path)
    parser.add_argument("--baseline", default="baseline")
    args = parser.parse_args()
    rows = [row for path in args.inputs for row in summarize_trials(path, args.baseline)]
    writer = csv.DictWriter(sys.stdout, fieldnames=list(rows[0]), lineterminator="\n")
    writer.writeheader()
    writer.writerows(rows)


if __name__ == "__main__":
    main()
