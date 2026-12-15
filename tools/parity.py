#!/usr/bin/env python3
"""Builds `docs/parity.md`: which of the original's runtime functions this port
has a counterpart for.

Run it from the repository root, with the two originals checked out beside it:

    ../vpinball    https://github.com/vpinball/vpinball
    ../pinmame     https://github.com/vpinball/pinmame

    python tools/parity.py

Why this exists
---------------

Chasing a symptom can only find code that is *wrong*. It can never find code
that is *absent*, because a function nobody translated produces no failure to
point at — only a table that feels off in a way nobody can reproduce on demand.
Half of the real divergences found in this port so far were omissions of that
kind: a ramp's floor joints, a flipper's contact handler, the spin damping for a
resting ball.

So this walks the original's runtime functions and asks, for each one, whether
the port names anything that could be it. A `?` is not proof of a correct
translation — only that somebody has been there. Turning a `?` into a verified
row means reading both sides.

What it deliberately ignores
----------------------------

Everything the port has no business having: the editor, serialisation, mesh
generation, the UI, and the COM property accessors. This is a player.
"""

import collections
import pathlib
import re
import subprocess

# The files of the original this port claims to translate. Adding a crate means
# adding its counterparts here; a file absent from this list is simply not
# counted, which is a lie of omission the ledger cannot detect on its own.
TARGETS = {
    "vpinball/src/physics": [
        "collide.cpp",
        "collideex.cpp",
        "hitball.cpp",
        "PhysicsEngine.cpp",
        "quadtree.cpp",
        "hitflipper.cpp",
        "hitplunger.cpp",
    ],
    "vpinball/src/parts": [
        "surface.cpp",
        "ramp.cpp",
        "rubber.cpp",
        "kicker.cpp",
        "trigger.cpp",
        "bumper.cpp",
        "gate.cpp",
        "spinner.cpp",
        "flipper.cpp",
        "hittarget.cpp",
    ],
    "pinmame/src/wpc": ["s11.c", "core.c"],
}

# Editor, serialisation, UI, mesh building and COM plumbing.
SKIP = re.compile(
    r"^(get_|put_|Interface|Render|Draw|UIRender|Set(Defaults|DefaultPhysics)"
    r"|WriteRegDefaults|CopyForPlay|UpdateStatusBarInfo|SaveData|LoadData"
    r"|InitLoad|InitPostLoad|InitVBA|GetTypeName|GetPTable|MoveOffset|GetCenter"
    r"|PutCenter|EndPlay|Delete|Uncreate|ClearForOverwrite|AddPoint|DoCommand"
    r"|GetProperty|IsTransparent|UpdatePropertyPanes|SetSelectState"
    r"|GetDialogPanes|ExportMesh|SetObjectPos|Flip[XY]|EditMenu"
    r"|GetBoundingVertices|UpdateBounds|GetDepth|PhysicRelease"
    r"|Generate\w+Mesh)"
)

# A C++ member definition, and a C function definition, at column zero.
CPP = re.compile(r"^[A-Za-z_][\w\s\*&:<>,]*?\b(\w+)::(\w+)\s*\(")
CFN = re.compile(
    r"^(?:INLINE\s+|static\s+)?"
    r"(?:void|int|float|UINT\d+|INT\d+|BOOL|char|double)\s+\**(\w+)\s*\("
)
KEYWORDS = {"if", "for", "while", "switch", "return", "else"}


def snake(name: str) -> str:
    """`ApplyFriction` to `apply_friction`, which is what the port would call it."""
    once = re.sub(r"(.)([A-Z][a-z]+)", r"\1_\2", name)
    return re.sub(r"([a-z0-9])([A-Z])", r"\1_\2", once).lower()


def main() -> None:
    root = pathlib.Path(__file__).resolve().parent.parent
    port = "\n".join(
        p.read_text(encoding="utf-8", errors="replace")
        for p in (root / "crates").rglob("*.rs")
    ).lower()

    rows: dict[str, list[tuple[str, int, bool]]] = collections.defaultdict(list)
    total = found = 0
    for directory, files in TARGETS.items():
        for name in files:
            path = root.parent / directory / name
            if not path.is_file():
                print(f"  (missing, not counted: {directory}/{name})")
                continue
            seen: set[str] = set()
            lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
            for number, line in enumerate(lines, 1):
                match = CPP.match(line)
                if match:
                    full, short = f"{match.group(1)}::{match.group(2)}", match.group(2)
                else:
                    plain = CFN.match(line)
                    if not plain:
                        continue
                    full = short = plain.group(1)
                if short in KEYWORDS or SKIP.match(short) or full in seen:
                    continue
                seen.add(full)
                total += 1
                here = short.lower() in port or snake(short) in port
                found += here
                rows[name].append((full, number, here))

    if not total:
        raise SystemExit("no originals found; check them out beside this repo")

    out = [
        "# Translation parity ledger",
        "",
        "Regenerate with `python tools/parity.py` from the project root.",
        "The scan checks selected C and C++ function names against all Rust text",
        "under `crates/`, including comments, tests and examples. Renamed functions",
        "can be missed and unrelated substrings can match. Review both implementations",
        "and run behavioral tests before drawing conclusions about fidelity.",
        "",
    ]
    for repo in ("vpinball", "pinmame"):
        checkout = root.parent / repo
        rev = "unversioned"
        if (checkout / ".git").exists():
            rev = subprocess.check_output(
                ["git", "-C", str(checkout), "rev-parse", "HEAD"], text=True
            ).strip()
        out.append(f"- {repo} `{rev}`")
    out += [
        "",
        "| | |",
        "|---|---|",
        f"| function names scanned | {total} |",
        f"| textual matches | {found} ({100 * found // total}%) |",
        f"| no textual match | {total - found} |",
        "",
    ]
    for name in sorted(rows):
        missing = [r for r in rows[name] if not r[2]]
        out.append(f"## {name} — {len(rows[name]) - len(missing)}/{len(rows[name])}")
        out.append("")
        if not missing:
            out.append("Every scanned name has a textual match.")
            out.append("")
            continue
        out.append("Names without a textual match")
        out.append("")
        out += [f"- [ ] `{full}` ({name}:{line})" for full, line, _ in missing]
        out.append("")

    (root / "docs" / "parity.md").write_text("\n".join(out), encoding="utf-8")
    print(f"docs/parity.md: {total} functions, {found} with a textual match, {total - found} without")


if __name__ == "__main__":
    main()
