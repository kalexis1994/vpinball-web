# Local ROM sessions

Run from the workspace root. Each process owns a table, a seed, and a cold
machine. VPX, VPB and legacy VPW inputs work as loose files or ZIP members. Both
packages are passed directly to Rust. Omit `--roms` for self-contained packages.

```powershell
python tools/autoplay.py "$HOME/vpinball/tables" --roms "$HOME/vpinball/roms" --runs 2 --seconds 240 --workers 4
python tools/autoplay.py "$HOME/vpinball/tables/Game.vpb" --runs 2 --require-completed
```

The default player uses the same Rust boards on desktop and WebAssembly.
Leave `VPW_PINMAME_DLL` unset for the Rust tests.
For a batch of supported ROM games, add `--require-completed` to exit
with an error on any unverified session. This includes short runs and
script-only tables. The default still allows partial startup checks.

| Board | Sets | Execution |
| --- | --- | --- |
| WPC DMD and Fliptronics | `t2_l8`, `taf_l7`, `tz_94h` | Rust, including WASM |
| WPC-S and WPC-95 | `tom_13`, `afm_113b`, `mm_109b` | Rust, including WASM |
| Stern SAM generation 1 | `twenty4_150` | Rust, including WASM |
| Stern SPIKE 1 | `gbust_117h` | Rust, native gameplay tested |
| System 11 | `diner_l4`, `esha_la3`, `f14_l1`, `pb_l5`, `taxi_l4`, `whirl_l3` | Rust, including WASM |
| Gottlieb System 80 | `circus7`, `hh`, `spiderm7` | Rust, including WASM |
| Data East | `jupk_600` | Rust, including WASM |
| Whitestar | `apollo13`, `lotr`, `monopoly`, `simpprty`, `sprk_103` | Rust, including WASM |

The table lists the 23 firmware profiles with game state maps in the native
autoplay probe. The map is selected by the actual loaded ROM. The optional
DLL has no live RAM reader here. A booted CPU alone cannot establish readiness.

## Ghostbusters LE

Set `VPW_GHOSTBUSTERS_VPW` and `VPW_GHOSTBUSTERS_MOD` to the local VPW 1.0
and CakeLancelot 1.3 VPX paths, and `VPW_ROMS` to the folder containing
`gbust_117h.zip`. Run `python tools/test_ghostbusters.py` for seeds 1 and 3
on physics profile 10.9. Each simulation starts from a cold boot.

The LE 1.17.0 map comes from the program's own ELF symbols. It reads
`ball_in_play`, the balls-per-game adjustment, `total_players`,
`extra_balls_earned` and the first little-endian 64-bit score in
`player_scores_buffer`. The monitor waits for `sys_gs_flags` to leave
endgame processing and show Game Over for 200 ms. The test requires a
trough pulse followed by upper playfield motion for each numbered ball.
Ball saves can cause several pulses on the same ball. Other revisions
need their own verified addresses.

## Audio checks

For a complete ROM game the probe requires at least 60 active 1/60-second
windows after the machine accepts Start. It measures the ROM stream before
adding mechanical effects. Tables with paired VPW Flipper_L0 and Flipper_R0
banks also report per-side peak levels from the mixer during play. The probe
samples these voices every 10 ms. A failed audio check sets `status` to
`failed` and records `audio_error`. Inspect `game_state` separately for the
score and Game Over. These checks measure signal presence, not sound fidelity.

To isolate both flippers and check a touch launch with the embedded ROMs,
set `VPW_F14_MOD_TABLE` and `VPW_APOLLO13_TABLE` to the VPW Mod v1.0 and
UnclePaulie VR 2.1.4 VPW files respectively. Run
`cargo test -p vpw-game --test packaged_audio -- --ignored`.

## Apollo 13

Set `VPW_APOLLO13_TABLE` to the UnclePaulie VR 2.1.4 VPW package.
For a loose VPX, also set `VPW_ROMS` to the directory containing `apollo13.zip`.
Run `python tools/test_apollo13.py` for three cold starts with the Rust board
on the table's own profile and another three with 10.9 forced.
The test follows the first two coils, switch 16, the ramp trigger, drains
and the numbered balls through Game Over.

The script fires AutoPlunger straight ahead at speed 35. Ramp026 disables
local physics and has an empty physics material. VPX uses a material with
zero friction in this case. Using playfield friction instead sends the ball
back down the ramp even after it has reached the upper half of the table.

Seeds 1 and 3 also exercise the staggered walls by the right slingshot.
VPX extends a wall face by half a ball radius vertically. In 10.9 this
can trap a ball against the opposite edge because overlapping edges
respond immediately. The port intentionally limits the face to its
authored height where a separate 3D edge covers it. The edge supplies
the contact time and inclined normal. The 10.8 profile retains the VPX
tolerance. Run `cargo test -p vpw-table --test wall_edges` to replay
the two-wall case without a table or ROM.

## Earthshaker

Set `VPW_EARTHSHAKER_TABLE` to the VPW 1.1 table and `VPW_ROMS` to the
directory containing `esha_la3.zip`. Run `python tools/test_earthshaker.py`
with the Rust board. The test forces profile 10.9 on seed 2. Before the
surface contact fixes, all three balls launched but the third stopped
making progress around 48 seconds and the ROM never reached Game Over
within 240 seconds.

Run `cargo test -p vpw-physics --test surface_profiles` without assets
to check wall and polygon contact timing, shared edges and recovery
from deep penetration of the playfield or glass.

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
output for seeds 1, 2, 3 and 5. Seeds 2, 3 and 5 also cover both mirror trigger
events. The reference DLL uses seeds 1 and 2 for startup checks and does
not provide Rust DAC counters.

On seed 3, the second ball enters VanishHole. The fall-through kicker
places it five units clear of the underside of the playfield. As in
VPX `HitPlane::HitTest`, the upper plane ignores a ball that is completely
behind it. The ball can then roll along Subway2 and trip switches 84 and
83. The regression checks both switch transitions and a top kickout pulse
on solenoid 21 between the second and third balls.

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

## Pre-DCS Williams and Data East audio

For `t2_l8`, `taf_l7` and `tz_94h`, the WPCS 6809 runs at 2 MHz with
the WPC host. U18 contains the fixed vectors and the first 16 bank pages.
Smaller chips repeat within their 512 KiB socket. Test the command IRQ,
reply latch, CVSD clock, volume and DAC with `cargo test -p vpw-wpc --lib wpcs`.
The speech decoder uses the shared CVSD model with the WPC89 output filter.

Jurassic Park uses the Data East DE2S board. Its 1 MHz host writes the
command latch through PIA 5 port B. The 2 MHz sound CPU runs U7 and polls
the latch. U17 and U21 repeat twice and four times respectively. The BSMT2000
shares its implementation with Whitestar. Run `cargo test -p vpw-de2s` and
`cargo test -p vpw-s11 --test integration` to check routing and reset.
The register maps and chip timing follow PinMAME revision `a979b50`
in `wmssnd.c`, `s11.c`, `desound.c` and `bsmt2000.c`.

## Checking board audio

Set `VPW_ROMS` to the ROM directory to include firmware in
`cargo test --release -p vpw-wpc --lib dcs`. For the browser test, set
`VPW_TABLE` and `VPW_ROM` to matching files and `VPW_EXPECT_ROM_AUDIO=1` before
running `npm --prefix web test -- tests/rom-game.spec.ts`.
For a VPW with embedded firmware, use the package as `VPW_TABLE` and set
`VPW_EMBEDDED_SET` to the expected ROM name instead of supplying `VPW_ROM`.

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
The same measurements in `gameplay_board_activity` start when a game begins.
The `varying` count includes only active blocks with a sample change greater
than one 16-bit PCM unit. A completed ROM game needs at least 60 such blocks.
This excludes a constant DC level and a single startup click.
`full_scale_frames` counts sample frames reaching either rail in at least
one channel. Divide by `sample_frames` for the fraction at full scale.
These checks detect silent output but cannot certify loudness or fidelity.

The `ac_rms_pcm16` array reports each channel in signed 16-bit units after
subtracting its mean. At factory settings the minimum gameplay AC RMS is
256 for `apollo13` and `jupk_600`, 768 for `monopoly`, `afm_113b`,
`tom_13`, `mm_109b`, `lotr` and `sprk_103`, 1024 for `esha_la3`,
`taxi_l4` and `simpprty`, 1600 for `pb_l5` and `whirl_l3`, and 3000
for `f14_l1` and `diner_l4`. These sets fail if both channels
fall below their threshold or either channel reaches full scale after Start.
`mixed_full_scale_frames` measures frames reaching 1.0 in either channel
after adding table effects and applying the mixer gains. This count must
stay at zero for every completed ROM game. The final mixer limits peaks
to 0.98 and uses the same gain on both channels, with a 100 ms detector
half-life. This also covers loud flippers coinciding with callouts.

### ROM and table balance

`gameplay_mix` observes both sources over the same stereo frames after
Start, after their volume controls and before the master and limiter.
`board_rms_pcm16` covers the ROM stream. `table_rms_pcm16` covers the
recordings played by the script, including backglass clips. Both remove
the mean independently per channel and average the two channel powers.
For script-only tables the measurement starts at the simulated Start
button press. This does not verify game completion.
`table_over_board_db` is positive for louder table recordings and null
when either signal is silent. A long quiet interval affects this metric.
Use matched seeds and the same table revision for comparisons.

`frames_reduced_over_10_percent` counts frames with limiter gain below
0.9. Divide by `frames` to compare games of different lengths. A peak
above 1 in the table bus can occur before limiting. The final output
must remain below full scale. Completed ROM games with a nonempty sound
bank, positive table volume and repeated flipper inputs also fail when
the table bus falls below one PCM16 unit of AC RMS.

The stereo reference is Visual Pinball `8e216d8c` and PinMAME `a979b50`.
The Machine control follows the backglass output, including the ROM.
Table controls playfield effects. A control value of 0.25 gives half
amplitude. VPX `SVOL` and the script's `TableSoundVolume` apply to table
recordings before the output controls. Playfield channels sum to mono
before panning. Backglass clips retain their stereo balance. The player
keeps its own master gain, linked limiter and optional boost above 100%.

The raw DE2S stereo API keeps PinMAME's 16-bit saturation. The player
combines both channels before saturation, preserving headroom for a peak
limiter at 0.89 full scale. It releases at approximately 6 dB per second.
Apollo 13 uses a fixed 48x cabinet gain before this limiter. Its factory
volume command `FE 2C FD` produced a peak of about 300 in the original
DLL during a 32-second switch replay. The gain targets a peak near 0.44
at that level while preserving the ROM controls and saved settings.

During seconds 24–45 of a seed 1 switch replay, PinMAME produced RMS
levels of 131 for Monopoly, 262 for Attack from Mars and 257 for Theatre
of Magic. Rust produced 136, 260 and 259 before calibration. The player
applies 16x to `monopoly` after stereo fold-down and 8x to `afm_113b` and
`tom_13` after DCS resampling, using the same limiter. These gains target
roughly 1800–2000 PCM units of gameplay AC RMS. Raw board measurements
and other revisions retain their original levels.

The same replay window gave the following results for the other measured
revisions. RMS is in PCM16 units before player gain, with stereo folded
to mono. Switch timing at 60 Hz can produce different calls and effects.

| ROM | Package | PinMAME RMS | Rust RMS | Cabinet gain |
|---|---|---:|---:|---:|
| `mm_109b` | Medieval Madness VPW | 277 | 275 | 7x |
| `lotr` | Lord of the Rings JPSalas | 401 | 395 | 5x |
| `lotr` | Lord of the Rings Valinor | 457 | 400 | 5x |
| `sprk_103` | South Park Bigus | 574 | 586 | 3.25x |
| `sprk_103` | South Park Hybrid | 634 | 720 | 3.25x |

The AT91 path combines channels before limiting at the firmware sample
rate. The raw stereo API remains available for hardware comparisons.
South Park Hybrid also exercises the limiter around 72.6 seconds on seed 1.
Its sound program starts all eleven BSMT voices at full volume on the same
sample. Check both gameplay RMS and peaks when changing these gains.

For the System 11 comparison, use a current libpinmame build with Williams
DAC offset correction. Give each machine eight seconds to initialize blank
NVRAM and restart it before replaying the switches. A single cold boot can
leave the game at the factory settings prompt. Compare AC RMS after
subtracting the mean, as a held DAC level can dominate the raw RMS.

For the Williams XS and CS sets, use the switch events from the current run. Changes
to the relay or auxiliary drivers can change the ball trajectory. Replay
switches 1 through 64 at 60 Hz in libpinmame and measure the 48 kHz mono
output. The seed 1 window from seconds 24 to 45 gave these AC RMS values
in PCM16 units before table effects.

| Table | PinMAME `a979b50` | Rust | PinMAME full-scale samples |
| --- | ---: | ---: | ---: |
| Earthshaker | 1669 | 1709 | 0 |
| Taxi | 2121 | 2172 | 0 |
| F-14 Tomcat, Prueba PHPR 10.9 | 10702 | 7766 | 7373 |
| F-14 Tomcat, v1.0 | 8802 | 7185 | 5654 |
| F-14 Tomcat, VPW Mod v1.0 | 10193 | 8475 | 3911 |
| Whirlwind | 5402 | 5313 | 43 |
| Pin-Bot | 3128 | 3112 | 0 |
| Diner, VPW Mod v1.0.2 | 6146 | 5931 | 4 |

The XS path applies the original percentage sends, including both FM
channels, a 10 Hz high-pass on the unsigned DAC signals and integer
HC55536 speech decoding. The player retains its 0.89 peak ceiling, which
lowers RMS on loud passages in F-14. These windows compare levels only.
Speech resampling and switch timing differ between the two emulators.

Diner uses the standalone System 11C board in `wmssnd_s11cs`. Its DAC
feeds the mixer at 100%, while `wmssnd_s11xs` uses two DACs at 25% each.
Both configurations send HC55536 speech at 100% and each YM2151 output
at 10%. For the Diner replay the two runs had matching quiet intervals
before Start. Over the full game, seeds 1 through 5 measured 4662 to 4881
in Rust. The 3000 floor catches the previous seed 1 result of 2037.

The Simpsons Pinball Party measured 728 in PinMAME and 731 in Rust before
its 2.5x player gain.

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
progress during startup.
Inspect warnings and errors separately and compare the same VPX hash, ROM hash,
seed, and duration across revisions.

### Confirming a game

Every 20 ms the probe reads individual bytes of board RAM without touching I/O.
A completed run requires idle firmware, a Start input, one player on ball one,
motion on every numbered ball in order, upper playfield travel, a positive
final score and an explicit Game Over signal. The signal must last 200 ms.
T2 L-8 retains its original credit check and exact Game Over tick. The legacy
`t2` object remains available. A short run with motion can be `unverified`
even when the ball is still in play. An empty playfield or a stopped score
cannot confirm Game Over. Check the final `status` for errors and timeouts.

The `game_state` object is null for unmapped sets and script-only games.
Its fields use the first player's score and the ROM's configured ball count.

- `started_ms` and `over_ms` are simulation times. Both start as null.
- `current_ball` retains the last valid number. `remaining` excludes the
  current ball and extra balls. Zero can mean the last ball is in play.
- `extra_balls` is null where the ROM has no mapped counter.
- `served` and `first_motion_ms` pair numbered balls with their first
  observed motion. Replays and multiball do not advance the number.
- `score` is the latest readable score, or null for unavailable digits.
  `inconsistent` flags changes in ball count, out-of-order numbers or
  sustained multiplayer state.

The extracted database in [game_state_maps.json](game_state_maps.json)
is adapted from [Pinball Memory Maps](https://github.com/tomlogic/pinball-memory-maps)
under [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/).
It records the source revision and attribution. Addresses are ordered
most significant byte first, including split scores. Only System 80 permits
blank leading BCD digits. Use a separate verified entry for each ROM revision.
