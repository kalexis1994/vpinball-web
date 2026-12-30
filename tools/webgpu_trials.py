"""Summarize paused WebGPU comparisons without mixing submission and GPU times."""
import argparse
import csv
import json
import math
from html import escape
from pathlib import Path
from statistics import median

from frame_charts import STYLE, panel


def summarize(path):
    trace = json.loads(path.read_text(encoding="utf-8"))
    state = trace["before"]
    trials = trace["trials"]
    if not state["romRunning"] or len(trials) != 3:
        raise ValueError(f"Incomplete ROM trial in {path}")
    source = trials[0].get("source")
    reference = trials[0].get("reference")
    before, after, paired = [], [], []
    for trial in trials:
        if trial["state"] != "done" or not trial["visuallyEquivalent"]:
            raise ValueError(f"Failed comparison in {path}: {trial}")
        if trial["source"] != source or trial["reference"] != reference:
            raise ValueError(f"Measurement source or baseline changed in {path}")
        settings = (trial["width"], trial["height"], trial["msaa"])
        if settings != (state["sceneWidth"], state["sceneHeight"], state["msaa"]):
            raise ValueError(f"Graphics settings changed in {path}")
        left, right = trial["referenceMs"], trial["currentMs"]
        if len(left) != 12 or len(right) != 12 or any(
            not math.isfinite(ms) or ms <= 0 for ms in left + right
        ):
            raise ValueError(f"Invalid measurements in {path}")
        before.append(median(left))
        after.append(median(right))
        paired.extend(b - a for a, b in zip(left, right))
    return {
        "table": trace["name"], "rom": state["romName"], "phase": trace["phase"],
        "reference": reference, "revision": trace["revision"], "source": source,
        "width": state["sceneWidth"], "height": state["sceneHeight"], "msaa": state["msaa"],
        "beforeMs": median(before), "afterMs": median(after),
        "pairedDeltaMs": median(paired),
        "wins": sum(t < 0 for t in paired), "ties": paired.count(0),
        "pairs": len(paired),
        **{key: max(t[key] for t in trials) for key in
           ("changedPixels", "maxDelta", "driftPixels", "driftMaxDelta")},
        "bundle": trace["bundle"], "browser": trace["browser"],
    }


def write_charts(directory, rows):
    html = ['<!doctype html><html lang="en"><meta charset="utf-8">',
            '<meta name="viewport" content="width=device-width, initial-scale=1">',
            f'<title>WebGPU shader trials</title><style>{STYLE}</style><body>',
            '<header><h1>WebGPU shader trials</h1>',
            '<p><b class="old">Before</b> and <b class="new">current</b> · '
            'Scene time in ms · Lower is faster · Each panel shows twelve pairs and their medians. '
            'Scales vary by panel.</p></header>']
    for phase, title in [("launch", "After launch"), ("attract", "Attract mode")]:
        html.append(f'<details {"open" if phase == "launch" else ""}><summary>{title}</summary>')
        for row in rows:
            if row["phase"] != phase:
                continue
            path = directory / f"{row['table']}.{phase}.shaders.json"
            trials = json.loads(path.read_text(encoding="utf-8"))["trials"]
            html.append(f'<article><h2>{escape(row["table"])} · {escape(row["rom"])}</h2>'
                        f'<p>{escape(row["source"])} · {row["width"]} × {row["height"]} · '
                        f'{row["msaa"]}× MSAA · Reference {escape(row["reference"])}</p><section>')
            for index, trial in enumerate(trials, 1):
                html.append(panel(f'Run {index}', list(enumerate(trial["referenceMs"])),
                                  list(enumerate(trial["currentMs"])), trial["beforeMs"],
                                  trial["afterMs"], paired=True))
            html.append(f'</section><p>Median paired change {row["pairedDeltaMs"]:+.4f} ms · '
                        f'{row["wins"]} of {row["pairs"]} faster · {row["ties"]} ties · '
                        f'At most {row["changedPixels"]} changed pixels · '
                        f'Maximum channel difference {row["maxDelta"]}/255 · '
                        f'Control {row["driftPixels"]} pixels</p></article>')
        html.append('</details>')
    (directory / "shaders.html").write_text("".join(html) + "</body></html>", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    directory = parser.parse_args().directory
    rows = [summarize(path) for path in sorted(directory.glob("*.shaders.json"))]
    if not rows:
        parser.error("No comparisons found")
    groups = {}
    for row in rows:
        groups.setdefault(row["bundle"], []).append(row)
    for group in groups.values():
        if len(group) != 2 or {row["phase"] for row in group} != {"attract", "launch"}:
            parser.error(f"Incomplete phases for {group[0]['table']}")
        for key in ("rom", "browser", "source", "reference", "revision", "width", "height", "msaa"):
            if group[0][key] != group[1][key]:
                parser.error(f"Inconsistent {key} for {group[0]['table']}")
    write_charts(directory, rows)
    with (directory / "shaders.csv").open("w", newline="", encoding="utf-8") as file:
        writer = csv.DictWriter(file, fieldnames=list(rows[0]))
        writer.writeheader()
        for row in rows:
            writer.writerow(row)
            print(f"{row['rom']:12} {row['phase']:8} {row['source']:13} "
                  f"{row['beforeMs']:.4f} -> {row['afterMs']:.4f} ms  "
                  f"paired {row['pairedDeltaMs']:+.4f}  "
                  f"{row['wins']}/{row['pairs']} faster  {row['ties']} ties  "
                  f"pixels {row['changedPixels']}  control {row['driftPixels']}")


if __name__ == "__main__":
    main()
