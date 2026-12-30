"""Build a standalone comparison of frame intervals and CPU work over time."""
import json
from html import escape
from pathlib import Path
from statistics import fmean

STYLE = """
body{margin:0 auto;padding:3vw;max-width:1200px;background:#0b1021;color:#f5f1e6;font:15px system-ui}
h1{letter-spacing:-.04em;font-size:34px;margin:4px 0}p,small{color:#b8c4e0}
header{position:sticky;top:0;padding:10px 0;background:#0b1021}
article{padding:18px 0;border-top:1px solid #344264}
h2{font-size:17px;margin:0 0 14px}summary{font-weight:700;cursor:pointer;padding:18px 0}
section{display:grid;grid-template-columns:repeat(3,1fr);gap:14px}
figure{margin:0;background:#151e36;border-radius:8px;padding:12px}
figcaption{display:flex;justify-content:space-between;gap:6px;font-weight:600}
svg{display:block;width:100%;margin-top:12px}text{font:10px system-ui;fill:#aebbd4}
.old{color:#ff89a8}.new{color:#63e4ce}
@media(max-width:840px){section{grid-template-columns:1fr}header{position:static}}
"""


def series(path: Path):
    frames = json.loads(path.read_text(encoding="utf-8"))["frames"]
    start = frames[0]["now"]
    previous = None
    samples = {key: {} for key in ("interval", "cpu", "sync")}
    for frame in frames:
        bucket = int((frame["now"] - start) / 100)
        if frame["presented"]:
            if previous is not None:
                samples["interval"].setdefault(bucket, []).append(frame["now"] - previous)
            previous = frame["now"]
        work = frame["step"] + frame["sync"] + frame["render"]
        samples["cpu"].setdefault(bucket, []).append(work)
        samples["sync"].setdefault(bucket, []).append(frame["sync"])
    return {key: [(t, fmean(group)) for t, group in data.items()] for key, data in samples.items()}


def panel(label, old, new, old_mean, new_mean):
    end = max(old[-1][0], new[-1][0], 1)
    top = int(max(v for _, v in old + new)) + 1
    svg = ['<svg viewBox="0 0 320 118" role="img">',
           f'<title>{label} in milliseconds over time</title>']
    for y, value in [(10, top), (53, top / 2), (96, 0)]:
        svg.append(f'<path stroke="#344264" d="M26 {y}h282"/><text x="0" y="{y+3}">{value:g}</text>')
    svg.append(f'<text x="26" y="112">0 s</text><text x="280" y="112">{end / 10:.1f} s</text>')
    for color, samples in [("#ff89a8", old), ("#63e4ce", new)]:
        points = " ".join(f"{26+282*t/end:.1f},{96-86*v/top:.2f}" for t, v in samples)
        svg.append(f'<polyline points="{points}" fill="none" stroke="{color}" stroke-width="1.8"/>')
    return (f'<figure><figcaption>{label}<span><b class="old">{old_mean:.2f}</b> → '
            f'<b class="new">{new_mean:.2f}</b> ms</span></figcaption>' + "".join(svg) + '</svg></figure>')


def chart_report(directory, baseline, rows, previous):
    html = ['<!doctype html><html lang="en"><meta charset="utf-8">',
            '<meta name="viewport" content="width=device-width, initial-scale=1">',
            f'<title>Frame timing comparison</title><style>{STYLE}</style><body>',
            '<header><h1>Frame timing comparison</h1>',
            f'<span class="old">Baseline · {escape(next(iter(previous.values()))["revision"])}</span>  /  ',
            f'<span class="new">Current · {escape(next(iter(rows.values()))["revision"])}</span>',
            '<p>100 ms windows · Lower is faster · Each panel uses its own scale. '
            'The values above the charts are means for the whole capture.</p></header>']
    for phase, title in [("launch", "Launch and flippers"), ("attract", "Attract mode")]:
        html.append(f'<details {"open" if phase == "launch" else ""}><summary>{title}</summary>')
        for key, row in rows.items():
            if key[1] != phase:
                continue
            old = previous[key]
            filename = f"{key[0]}.{phase}.json"
            first, second = series(baseline / filename), series(directory / filename)
            html.append(f'<article><h2>{escape(key[0])}</h2><section>')
            for name, label, metric in [("interval", "Frame interval", "meanMs"),
                                        ("cpu", "CPU work", "cpuMs"), ("sync", "Scene sync", "syncMs")]:
                html.append(panel(label, first[name], second[name], old[metric], row[metric]))
            html.append(f'</section><p>FPS {old["fps"]:.1f} → {row["fps"]:.1f} · '
                        f'P95 {old["p95Ms"]:.2f} → {row["p95Ms"]:.2f} ms · '
                        f'P99 {old["p99Ms"]:.2f} → {row["p99Ms"]:.2f} ms · '
                        f'Frames with motion {old["movingPct"]:.0f}% → {row["movingPct"]:.0f}% · '
                        f'Attempt {old["attempt"]} → {row["attempt"]}</p></article>')
        html.append('</details>')
    (directory / "comparison.html").write_text("".join(html) + "</body></html>", encoding="utf-8")
