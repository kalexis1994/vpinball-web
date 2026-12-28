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
| WPC-S and WPC-95 | `tom_13`, `tom_14hb`, `afm_113b`, `mm_109b` | Rust, including WASM |
| Stern SAM generation 1 | `twenty4_150` | Rust, including WASM |

Only these profiles have been wired up. A booted CPU does not establish that
the ROM is ready for play.

## Theatre of Magic

Use the complete arcade set `tom_13.zip` (1.3X) for play. PinMAME lists
`tom_14hb` as a 1.4H Coin Play clone. The two sets use the same six DCS
chips but different U6 programs. The 1.4H family expects a different U22
PIC. The local 1.4HB set stops at `INCORRECT U22 FOR THIS GAME` with
standard startup tests in both Rust and PinMAME a979b50.

When a table requests `tom_14hb`, the controller prefers `tom_13` if
present. The browser shows the selected set and keeps its saves separate.
The VPX, both ZIP files and startup checks remain unchanged. To test the
clone alone, provide only its archive. Inspect `loaded_set`, `rom_hashes`
and `serve` in the session results. For the NZ-TT 1.1 table, expect a pulse
on coil 1 followed by a new closure on switch 15 and upper playfield travel.
The switch comes from the indexed `Switches_Hit` collection event.

Set `VPW_TOM_TABLE` to the NZ-TT 1.1 VPX file and `VPW_ROMS` to the
ROM directory. Run `python tools/test_theatre_of_magic.py` to check
the actual loaded ZIP, serve sequence, switch events and Rust sound
output for two deterministic inputs. The same test supports the reference
DLL below, which does not provide Rust DAC counters.

Run the browser test with `VPW_ROM` pointing to the arcade set. Optionally
set `VPW_ALTERNATE_ROM` to the clone to verify selection when both arrive
in the same import.

## Stern SAM audio

The SAM1 firmware in `twenty4_150` generates PCM on the ARM itself. The
low halfword latches the right channel and the high halfword commits the
stereo pair. PIO writes control PCM1755 volume, mute and channel enable.
Six frames per 4008 Hz fast interrupt slightly exceed the 24 kHz DAC
clock. The Rust player corrects drift at the DAC so that sound playback
does not change the simulated clock. The stereo mixer runs at 48 kHz.
Check both the DAC counters and the signal after Start. Firmware can
write silence throughout the attract sequence.

## Williams DCS audio

The Rust player runs the ADSP-2105 firmware from the local sound chips for
`afm_113b`, `mm_109b` (DCS-95), `tom_13` and `tom_14hb` (original DCS). A CPU-only ZIP
retains the silent startup path. A partial sound set reports the missing chip.
The original board uses a program-space latch. DCS-95 uses a data-space
latch and a second ROM bank register. Both feed the mixer at 48 kHz from
the 31.25 kHz mono serial output. SPORT1 snapshots successive quarters
of the ADSP circular buffer and requests IRQ1 on wrap. During a DSP reset,
the DAC drains queued transfers and holds its last sample until playback
resumes. A cold reset clears the held value. Both DCS and SAM
use a shared windowed-sinc interpolator with separate channel histories.

## Checking board audio

Set `VPW_ROMS` to the ROM directory to include firmware in
`cargo test --release -p vpw-wpc --lib dcs`. For the browser test, set
`VPW_TABLE` and `VPW_ROM` to matching files and `VPW_EXPECT_ROM_AUDIO=1` before
running `npm --prefix web test -- tests/rom-game.spec.ts`.

For DCS the autoplay JSON field `rom_audio` counts native DAC samples, nonzero
samples after the first Start input, peak magnitude, command bytes, unread
command overwrites, replies and reset writes. The last reset and the first
subsequent nonzero output are timed in milliseconds after Start is pressed,
relative to the simulation clock. These counters exclude mechanical
sounds. They detect silence and interrupted streams without storing audio.
They cannot establish waveform or perceptual equivalence to PinMAME.

For SAM, inspect stereo frames written and played, per-channel levels,
volume and FIFO drops. The Rust probe also measures `board_activity`
before mechanical mixing. Times are zero-based 60 Hz blocks. A block
is active if either channel exceeds 10 in 16-bit PCM units. Each entry
in `quiet_runs` gives the start and length of a gap of at least seven
blocks between active blocks. Trailing silence is counted separately.
A held DC level can exceed this threshold, so check the raw DAC counters
and reset timings as well when diagnosing a dropout.

Run `cargo test --release -p vpw-game --test rom_boards` with `VPW_ROMS`
set to include the SAM coin and Start sequence without a VPX. A positive
browser sound rate alone only confirms that the firmware writes samples.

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
