# Stern SPIKE 1

The Rust controller runs the ARM Linux program, schedules guest threads and
connects the Node Bus to playfield switches, solenoids, lamps and motors.
It also delivers DMD frames and stereo DAC samples to the player.
Ghostbusters LE 1.17.0 has completed three-ball games on VPW 1.0 and
CakeLancelot 1.3 in the native Rust simulator. Primus MW Mod 1.4 (firmware
1.04.0), The Pabst Can Crusher 1.4 (firmware 1.02.0) and Whoa Nellie!
2.1.4 (firmware 1.55.0) have completed three-ball games in Chrome
using the SPIKE 1 editions of these tables.

The reference is [PinMAME a979b50](https://github.com/vpinball/pinmame/tree/a979b50/src/spike1)
and its [driver](https://github.com/vpinball/pinmame/blob/a979b50/src/wpc/spike1.c).
The cabinet script comes from [Visual Pinball 8e216d8c](https://github.com/vpinball/vpinball/blob/8e216d8c/src/scripts/spike1.vbs).
The ARM interpreter is isolated from the existing ARM7 sound board.

## Local firmware

Use a complete standalone set. The current manifests cover Ghostbusters LE
1.17.0 (`gbust_117h`), Primus 1.03.0 and 1.04.0 (`primus_103` and
`primus_104`), The Pabst Can Crusher 1.01.0 and 1.02.0 (`pabst_101`
and `pabst_102`) and Whoa Nellie! 1.55.0 (`wnbjm_155`).
Ghostbusters Pro uses a different program.
Keep the VPX table, optional Nixie layout and firmware
distinct. The firmware importer accepts plain, uncompressed SPKS entries and
uses the SEND trailer to skip any installer before the SPKS data.

Run from the workspace root with your own files. The output ZIP must not exist.

```powershell
cargo run -p vpw-spike1 --example spike1_import -- Ghostbusters_le-1_17_0.spk gbust_117h.zip
cargo run -p vpw-spike1 --example spike1_probe -- gbust_117h.zip --verify
```

### SPIKE 1 tables with mechanical score reels

The 1.4 releases request `primus_103` and `pabst_101` respectively.
The player prefers the exact set, then tries the parent with identical
wiring when the requested archive is missing. Keep the original script and ZIP name intact.
Import the extracted VPX and the generated ZIP together in Settings → Content.

For Primus MW Mod 1.4 run the following commands.

```powershell
cargo run -p vpw-spike1 --example spike1_import -- primus-1_04_0.spk primus_104.zip
$env:VPW_PRIMUS_104 = (Resolve-Path primus_104.zip).Path
cargo test -p vpw-spike1 --test reel_games -- primus --ignored
$env:VPW_PRIMUS_TABLE = (Resolve-Path 'Primus (Stern 2018) 1.4 MW Mod.vpx').Path
$env:VPW_BROWSER_CHANNEL = 'chrome'
$env:VPW_FULL_GAME = '1'
npm --prefix web test -- spike1-performance -g primus
```

For The Pabst Can Crusher 1.4 use the VPX from the SPIKE 1 release.
The table script uses the ROM soundtrack and does not request external MP3s.

```powershell
cargo run -p vpw-spike1 --example spike1_import -- can_crusher-1_02_0.spk pabst_102.zip
$env:VPW_PABST_102 = (Resolve-Path pabst_102.zip).Path
cargo test -p vpw-spike1 --test reel_games -- pabst --ignored
$env:VPW_PABST_TABLE = (Resolve-Path 'The Pabst Can Crusher (Stern 2016) v1.4.vpx').Path
$env:VPW_BROWSER_CHANNEL = 'chrome'
$env:VPW_FULL_GAME = '1'
npm --prefix web test -- spike1-performance -g pabst
```

For Whoa Nellie! Big Juicy Melons 2.1.4 apply the matching SPIKE 1
`.dif` to a copy of the original VPX first. The patched script requests
`wnbjm_155`. Its firmware directory is case-sensitive (`WN`). This game
uses five nodes on firmware 0.28.0 and a 24 kHz stereo stream, compared
with seven nodes on 0.65.0 and 44.1 kHz for the two parent sets above.

```powershell
cargo run -p vpw-spike1 --example spike1_import -- WN-1_55_0.spk wnbjm_155.zip
$env:VPW_WNBJM_155 = (Resolve-Path wnbjm_155.zip).Path
cargo test -p vpw-spike1 --test reel_games -- whoa_nellie --ignored
$env:VPW_WHOA_NELLIE_TABLE = (Resolve-Path 'Whoa Nellie! Big Juicy Melons (Stern 2015) v2.1.4.vpx').Path
$env:VPW_WHOA_NELLIE_BACKGLASS = [IO.Path]::ChangeExtension($env:VPW_WHOA_NELLIE_TABLE, 'directB2S')
$env:VPW_BROWSER_CHANNEL = 'chrome'
$env:VPW_FULL_GAME = '1'
npm --prefix web test -- spike1-performance -g whoa-nellie
```

The board test checks the trough opto, credit reel, serve coil, first ball
lamp, node firmware versions and audio after the serve. The browser test
checks flipper coils and physical ball travel. Full-game mode follows the
script's reel values and Game Over lamps, waits 25 seconds for the attract
sequence and checks that the trough switch opens after the next eject.
The score comes from stepper positions 0–3 and the credit count from
stepper 4. The native simulator's RAM-based game state monitor has no
map for these three games.

### Backglass and score drums

Import a matching `.directB2S` alongside the VPX or separately after
importing the table. The file stems must match, ignoring case. The import
also accepts a ZIP containing both files. Each sidecar belongs to one
edition of a table and is removed with it. The original VPX is unchanged.

The Rust player also reads a single embedded `.directb2s` from a VPW package.
A separately imported companion takes precedence. The primary `B2S.Server`
forwards ROM calls to the shared controller. LoadEM can run it without
firmware, while VPMALT uses an independent display server.
It reads the backglass image, mechanical reel faces, position and spacing,
numbered light overlays and timed startup groups. Score and credit drums
follow PinMAME mechanism positions. The HUD and generated 3D cabinet share
one texture. Tables with a custom 3D head keep their authored meshes and
use DirectB2S for the floating HUD. Without a sidecar, these three games use the VPX artwork and a
generated score panel. Backglass LED windows accept ROM segments,
`B2SSetLED`, `B2SSetLEDDisplay` and numeric scores. The Rust rasterizer
approximates Dream7 glass, glow and stroke geometry for 7, 10 and 14
segments. DMD-parent windows participate in digit addressing but are
not painted on the backglass. External executables and DOF are unsupported.

The Whoa Nellie browser test checks for five external reels when the
backglass variable is supplied. To validate the actual artwork and lamp
bindings separately, set `VPW_WHOA_NELLIE_BACKGLASS` to the companion file
and `VPW_PINBOT_PACKAGE` to the PIN-BOT VPW with its embedded glass.
Run `cargo test -p vpw-render --lib direct_b2s -- --include-ignored`.

### Boot diagnostics

The probe checks file names, sizes and directory CRCs before loading the
program. Use `--verify` to stream every file through its CRC check and
`--trace` to log syscalls except high-frequency scheduler yields. The probe
allows ten seconds of virtual time at 400 MHz, including idle time.
Override this with `VPW_PROBE_SECONDS`. A successful boot requires the guest
to keep running, report versions for all nodes, poll inputs, deliver DMD
frames and complete the interval without rejected packets.
The last audio buffer can hold a second of samples. Check for nonzero PCM
and lit DMD dots separately from the transfer counts.

## Guest environment

- The ARM loop keeps the user register bank in a local array for common
  arithmetic, transfers and branches. Each fetch reads the current word
  from resident RAM. Thumb, syscalls, nonresident fetches and unsupported
  fast-path encodings fall back to `arm32_cpu`. Pass `--single-step` to
  `spike1_probe` to run the same guest entirely through the reference path.
  Compare the two runs with identical `VPW_PROBE_SECONDS`, firmware and
  build profile, including the counters and final display output.
- The ARM interpreter charges a cycle per instruction. Each runnable thread
  gets up to 200,000 cycles. TLS, signal masks, sleep, futex waits and poll
  deadlines follow the thread across calls to `Process::run`. The RTC uses a
  fixed initial epoch for repeatable runs. This is an instruction budget,
  not a cycle-accurate model of the CPU.
- The guest can see the manifest under `/games/<folder>`, virtual devices and
  in-memory files under `/data` and `/tmp`. Writable files share a 32 MiB
  limit. Files and I²C EEPROM contents reset at the next cold boot. Guest
  paths never resolve against the host filesystem.
- The read-only file window starts at `0x20000000`. The cache holds up to
  256 pages of 4 KiB. Members over 8 MiB need the ZIP stored method for
  random access, as produced by the importer. The player still needs room
  for the original ZIP. Only the full audit verifies every asset CRC.
- GPIO setup and scheduling hints follow the reference's permissive behavior.
  CPU-board input levels can be supplied with `set_cpu_inputs`. No physical
  cabinet is attached.

## Node Bus

The guest's ELF symbols and SDK tables define the node order, part IDs,
input polarity and the mapping between script numbers and device pins.
Both UART paths share one half-duplex line. Replies become readable after
the request and response transmission times have elapsed on the guest
clock. Poll, select, partial reads, flush and drain use that clock.

The device models handle switch transitions, coil pulses and reflexes,
packed and contiguous LED fades, stepper moves and home switches, and
encoder feedback including Slimer's travel limits. The Ecto insert tracks
frame and brightness commands.
Rendering the secondary LCD and persisting NVRAM across boots are pending.
The probe reports fallback commands separately from malformed frames.
Ghostbusters sends `0x43`, `0xf0`, `0xf1` and `0xfa` during the launch
test. Full three-ball sessions also send `0xf3` once. These five commands
use the reference's default reply behavior.

## Regression checks

```powershell
cargo test -p vpw-spike1
$env:VPW_GBUST_117H = (Resolve-Path gbust_117h.zip).Path
cargo test -p vpw-spike1 --test ghostbusters -- --ignored
cargo check -p vpw-player --target wasm32-unknown-unknown
```

The opt-in ROM test verifies the archive and compares single-step boot
against optimized execution with a different slice size. It checks node
discovery, motor calibration, coin and start
inputs, the trough solenoid and identical stereo samples through game start.
To exercise a VPX with
`gbust_117h.zip` in the current directory, use a fresh PowerShell session
without `VPW_PINMAME_DLL`. Inspect `spike1_bus` in the resulting JSON.

```powershell
cargo run -p vpw-game --example corpus_probe -- table.vpx web/src/scripts 240 . --physics-profile 10.9 --autoplay 1
```

For a separate comparison on Windows x64, use a SPIKE-enabled build of
libpinmame matching the ABI in `vpw-game/src/controller/pinmame.rs`. Set
`VPW_PINMAME_DLL` only in the process running the native probe.

```powershell
$env:VPW_PINMAME_DLL = (Resolve-Path pinmame64.dll).Path
cargo run -p vpw-game --example corpus_probe -- table.vpx web/src/scripts 125 . --physics-profile 10.9 --autoplay 1
```

Check the loaded set, first trough pulse, ball motion, upper playfield
crossing and script errors independently. The native backend uses PinMAME
for the board and the Rust engine for the table. Its SPIKE driver uses a
separate guest address space behind a dummy MAME memory map. The DLL probe
therefore reports `unverified` for game state. It also lacks ROM audio
capture. See [autoplay](../../tools/autoplay.md) for full Rust validation.

## Browser performance

From the workspace root, build the release player and provide local paths.
The browser test uses Playwright with Chrome, the normal library import
and the game's default settings. Each table runs in a fresh context.

```powershell
cargo build --locked --release -p vpw-player --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir web/src/wasm target/wasm32-unknown-unknown/release/vpw_player.wasm
$env:VPW_BROWSER_CHANNEL = 'chrome'
$env:VPW_GBUST_117H = (Resolve-Path gbust_117h.zip).Path
$env:VPW_GHOSTBUSTERS_VPW = (Resolve-Path vpw.vpx).Path
$env:VPW_GHOSTBUSTERS_MOD = (Resolve-Path mod.vpx).Path
npm --prefix web test -- spike1-performance --workers=1
```

The test inserts credits, presses Start, launches and operates the flippers.
It checks the eject driver, playfield motion and audio production. Reports
and screenshots stay under `target/spike1-test/browser`. Compare FPS and
ticks per wall second together over seconds 16–30 of simulated time. The
target is 1,000 ticks per second. Board time includes audio mixing. WASM
memory is the capacity of the player instance, excluding the GPU, browser
and separate lightmap worker. Load time ends when polling sees the running ROM.
The JSON report also includes WASM capacity at each loading phase. Set
`VPW_FIXED_RESOLUTION=1` to disable adaptive scaling after launch and
check every gameplay sample against the 1280 × 720 viewport.

Large external firmware ZIPs stay in IndexedDB. Each worker with
`FileReaderSync` caches up to sixteen 128 KiB blocks per open archive.
On the main thread the archive stays in a JavaScript typed array. The
player spreads SPIKE catch-up over frames with at most 40 ticks per frame
and the same 250 ms backlog limit as other boards.

To locate instruction hotspots independently, run
`cargo run -p vpw-spike1 --example spike1_profile -- gbust_117h.zip`.
It prints decimal guest PCs and sample counts for active slices after Start.
