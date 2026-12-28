# Local ROM sessions

Run from the workspace root. Each process owns a table, a seed, and a cold
machine. Use the local VPX and ROM directories directly.

```powershell
python tools/autoplay.py "$HOME/vpinball/tables" --roms "$HOME/vpinball/roms" --runs 2 --seconds 60 --workers 4
```

The default player uses the same Rust boards on desktop and WebAssembly.
Leave `VPW_PINMAME_DLL` unset for the Rust tests.

| Board | Sets | Execution |
| --- | --- | --- |
| WPC DMD and Fliptronics | `t2_l8`, `taf_l7`, `tz_94h` | Rust, including WASM |
| WPC-S and WPC-95 | `tom_14hb`, `afm_113b`, `mm_109b` | Rust, including WASM |
| Stern SAM generation 1 | `twenty4_150` | Rust, including WASM |

Only these profiles have been wired up. A booted CPU does not establish that
the ROM is ready for play. In particular, check the DMD and the serve trace
for Theatre of Magic. SAM sound synthesis is not implemented.

## Williams DCS audio

The Rust player runs the ADSP-2105 firmware from the local sound chips for
`afm_113b`, `mm_109b` (DCS-95) and `tom_14hb` (original DCS). A CPU-only ZIP
retains the silent startup path. A partial sound set reports the missing chip.
The original board uses a program-space latch. DCS-95 uses a data-space
latch and a second ROM bank register. Both feed the mixer at 48 kHz from
the 31.25 kHz mono serial output.

Set `VPW_ROMS` to the ROM directory to include firmware in
`cargo test --release -p vpw-wpc --lib dcs`. For the browser test, set
`VPW_TABLE` and `VPW_ROM` to matching files and `VPW_EXPECT_DCS=1` before
running `npm --prefix web test -- tests/rom-game.spec.ts`.

The autoplay JSON field `rom_audio` counts native DAC samples, nonzero
samples after the first Start input, peak magnitude, command bytes, unread
command overwrites, replies and reset writes. The last reset and the first
subsequent nonzero output are timed in milliseconds after Start is pressed,
relative to the simulation clock. These counters exclude mechanical
sounds. They detect silence and interrupted streams without storing audio.
They cannot establish waveform or perceptual equivalence to PinMAME.

## Optional comparison on Windows x64

For the WPC-S, WPC-95 and SAM sets above, set `VPW_PINMAME_DLL` to the
absolute path of a trusted `pinmame64.dll` with the `libpinmame.h` ABI from
PinMAME revision `a979b50`. Use a different report path for the comparison.
The DLL runs native code and is never loaded by WebAssembly.

PinMAME is process-global. The simulator runs one session per process,
disables keyboard input, and synchronizes board frames with the physics clock.
Each session uses a temporary directory with only the requested ROM archive.
WPC-S and WPC-95 complete an initial factory boot before the timed run. The
second boot uses that session's NVRAM. No existing player NVRAM is imported.
Native audio callbacks provide timing only.

## Reading results

Results are JSON Lines. For the six additional sets, `serve` records the first
release coil edge after Start, the following shooter switch closure, and the
first subsequent upper-playfield movement in milliseconds. A missing contact
produces a timeout even when a captive ball moves. These events establish
progress during startup. Only the T2 decoder can currently confirm Game Over.
Inspect warnings and errors separately and compare the same VPX hash, ROM hash,
seed, and duration across revisions.
