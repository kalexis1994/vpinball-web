# Local ROM sessions

Run from the workspace root. Each process owns a table, a seed, and a cold
machine. Use the local VPX and ROM directories directly.

```powershell
$env:VPW_PINMAME_DLL = (Resolve-Path ../pinmame/build/Release/pinmame64.dll).Path
python tools/autoplay.py "$HOME/vpinball/tables" --roms "$HOME/vpinball/roms" --runs 2 --seconds 60 --workers 4
```

The optional DLL runs native code. Use a trusted Win64 build matching the
`libpinmame.h` ABI in PinMAME revision `a979b50`. The example assumes a sibling
checkout. Set the variable only when testing the following native sets.

| Board | Sets | Execution |
| --- | --- | --- |
| WPC DMD and Fliptronics | `t2_l8`, `taf_l7`, `tz_94h` | Rust, including WASM |
| WPC-S and WPC-95 | `tom_14hb`, `afm_113b`, `mm_109b` | Windows x64 with libpinmame |
| Stern SAM | `twenty4_150` | Windows x64 with libpinmame |

PinMAME is process-global. The simulator runs one session per process,
disables keyboard input, and synchronizes board frames with the physics clock.
Each session uses a temporary directory with only the requested ROM archive.
WPC-S and WPC-95 complete an initial factory boot before the timed run. The
second boot uses that session's NVRAM. No existing player NVRAM is imported.
Native audio callbacks provide timing only.

Results are JSON Lines. For the six additional sets, `serve` records the first
release coil edge after Start, the following shooter switch closure, and the
first subsequent upper-playfield movement in milliseconds. A missing contact
produces a timeout even when a captive ball moves. These events establish
progress during startup. Only the T2 decoder can currently confirm Game Over.
Inspect warnings and errors separately and compare the same VPX hash, ROM hash,
seed, and duration across revisions.
