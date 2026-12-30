# Frame budget and visual regression

For on-device A/B tests of the scene shaders, see the
[paused WebGPU benchmark](webgpu-benchmark.md).

The first comparison isolates one change to `Items::by_index`. The old renderer
searched every named item for each primitive's image, appearance, transform
and linked lamp. With P dynamic primitives and N items, that portion of
synchronization could do O(P × N) work per frame. A vector keyed by the original
VPX index reduces it to O(P). An unnamed item keeps an empty slot. Duplicate
names still have distinct indices. Name lookup and iteration order are unchanged.
The slot contains a reference to the live object so script edits remain visible.
There is no new transform cache, second copy of the scene, or change in physics
frequency, shader code, sample count, or resolution.

## First experiment — direct item lookup

The Windows test system used a Ryzen 5 5600X, RTX 3080 and Chrome
159.0.8154.113 with WebGPU at 1280 × 720, 4× MSAA and physics profile 10.8.
Both builds included the same instrumentation on top of `5860c8d`.
The two runs recorded 25,205 frames and 3,825 GPU samples across exhibition
and launch. The tables below cover launch only. Each pair shows the linear
lookup followed by the direct lookup. Times are in milliseconds per frame.

| Bundle and ROM | Mean interval | P95 interval | FPS | CPU work | Scene sync | GPU work |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Apollo 13 · apollo13 | 6.076 → 6.067 | 6.2 → 6.2 | 164.6 → 164.8 | 3.166 → 2.737 | 0.720 → 0.334 | 1.237 → 1.440 |
| Attack from Mars · afm_113b | 6.067 → 6.067 | 6.2 → 6.1 | 164.8 → 164.8 | 2.109 → 1.990 | 0.163 → 0.149 | 0.734 → 0.816 |
| Circus · circus7 | 6.158 → 6.143 | 6.2 → 6.2 | 162.4 → 162.8 | 2.702 → 2.123 | 0.730 → 0.235 | 1.288 → 1.468 |
| F-14 Tomcat VPW Mod · f14_l1 | 6.192 → 6.207 | 6.2 → 6.2 | 161.5 → 161.1 | 3.528 → 3.060 | 0.849 → 0.311 | 1.067 → 0.966 |
| Medieval Madness · mm_109b | 7.138 → 6.125 | 12.2 → 6.2 | 140.1 → 163.3 | 5.587 → 3.908 | 1.996 → 0.554 | 1.821 → 1.511 |
| Terminator 2 · t2_l8 | 6.067 → 6.067 | 6.1 → 6.2 | 164.8 → 164.8 | 2.188 → 2.117 | 0.280 → 0.217 | 1.378 → 1.356 |

Direct lookup reduced sync time on all six tables. Medieval Madness saved
1.442 ms in sync and its P99 interval fell from 12.2 to 6.2 ms. Most other
tables already approached the observed 165 Hz ceiling. F-14 retained a
12.1 ms P99 despite the CPU savings. GPU times rose on three tables with
unchanged shaders. One pair of runs with different ball paths cannot
attribute these variations to the change. Launch attempt numbers matched
across builds and all six tables sustained around 1,000 physics ticks/s.

### Where the time went after the change

| Table | Physics | Board | Other step | Render CPU | GPU scene | GPU reflection | GPU post |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Apollo 13 | 0.106 | 0.460 | 1.442 | 0.396 | 0.798 | 0.116 | 0.453 |
| Attack from Mars | 0.086 | 0.858 | 0.705 | 0.192 | 0.432 | 0.091 | 0.210 |
| Circus | 0.118 | 0.206 | 1.301 | 0.262 | 1.039 | 0.074 | 0.310 |
| F-14 Tomcat | 0.067 | 0.468 | 1.802 | 0.411 | 0.595 | 0.094 | 0.218 |
| Medieval Madness | 0.057 | 0.964 | 2.034 | 0.299 | 1.205 | 0.065 | 0.208 |
| Terminator 2 | 0.055 | 0.387 | 1.164 | 0.294 | 0.926 | 0.211 | 0.169 |

The next CPU measurement should isolate event dispatch, timers and animation
within other step time, especially on Medieval Madness and F-14. On the GPU,
split the main scene into opaque, transparent and lighting work before changing
shaders. Repeat the measurement on mobile hardware before prioritizing mobile
work. Native renders matched exactly at all 18 fixed positions. The live
item parity test matched 6,666 named objects and two empty slots.

## Second experiment — VBScript and event dispatch

Use `e04e6df` with the extra phase clocks as the baseline. The clocks are
opt-in. They run in both measurements and add some overhead at 1,000 Hz.
Compare the two builds with the same clocks rather than mixing results
with the first experiment.

The five new columns are disjoint portions of `otherStepMs`. Each one
includes the VBScript handlers it invokes, so the sum `scriptPhasesMs`
also includes host work such as lamp fades. The remainder of `otherStepMs`
includes controls, clock reads, display updates and telemetry.

| Phase | Work covered | Change under test |
| --- | --- | --- |
| `eventsMs` | Physics event dispatch, target slides and announcements | Index collision owners and triggers once. Visit only drop targets, in file order. The owner index costs one machine word per shape. |
| `tickTimersMs` | Checking the table clock and firing due handlers | Rebuild the ordered timer list only on membership changes. Rearming restarts the countdown even when membership stays the same. |
| `gameSyncMs` | Timer interval −2 after physics | Read the live interval each phase. Keep the snapshot of due timers stable while callbacks run. |
| `animationMs` | Light sequences, lamp updates and Animate handlers | Prepare event names and collection arguments once. Resolve the current procedure on every dispatch so a later script can replace it. |
| `frameTimersMs` | Timer interval −1 before rendering | Share the timer and procedure dispatch paths while preserving the original call order. |

Short procedure calls reuse their evaluated argument vector for up to six
distinct parameters. The existing map handles longer or repeated parameter
names. ByRef storage, ByVal copies, array locks and local scope still apply.
Single-index array writes use stack storage. The interpreter caches parsed
expressions and simple generated calls or assignments, with separate limits
of 128 entries of up to 256 source bytes each. It always evaluates the syntax
in the current scope and leaves generated definitions uncached.

### Browser results

The same desktop and settings as the first experiment produced 25,367 frames
and 3,851 GPU samples across both builds and phases. All six ROMs ran at
about 1,000 simulation ticks per second. Each table needed the same number
of launch attempts in both builds. Values below are launch means in ms.
Events are included in script phases, which are included in CPU work.

| Table | Events and targets | Script phases | CPU work | Frame interval | P95 interval |
| --- | ---: | ---: | ---: | ---: | ---: |
| Apollo 13 | 0.025 → 0.006 | 1.271 → 1.287 | 2.813 → 2.759 | 6.067 → 6.067 | 6.2 → 6.2 |
| Attack from Mars | 0.015 → 0.003 | 0.678 → 0.823 | 2.225 → 2.410 | 6.067 → 6.066 | 6.2 → 6.1 |
| Circus | 0.038 → 0.005 | 1.163 → 0.989 | 2.621 → 2.065 | 6.124 → 6.138 | 6.2 → 6.2 |
| F-14 Tomcat VPW Mod | 0.061 → 0.005 | 2.301 → 1.562 | 4.525 → 2.937 | 7.257 → 6.129 | 12.2 → 6.2 |
| Medieval Madness | 0.026 → 0.004 | 1.858 → 1.837 | 3.837 → 3.814 | 6.104 → 6.129 | 6.2 → 6.1 |
| Terminator 2 | 0.017 → 0.005 | 0.706 → 0.706 | 2.082 → 2.042 | 6.067 → 6.067 | 6.2 → 6.2 |

The equal-weight mean for events and targets fell from 0.0302 to 0.0047 ms,
with savings on every table. Script phases fell from 1.330 to 1.201 ms.
F-14 accounts for most of that difference. Its board time also fell from
0.698 to 0.474 ms without board changes. Attack from Mars showed the opposite
pattern during launch, including a 0.140 ms increase in board time. Its
attract script phases fell from 0.814 to 0.768 ms. Repeat alternating browser
runs to isolate smaller effects, especially the tick timers on Attack from Mars.
The current comparison measures the combined changes and cannot assign a
speedup to each interpreter optimization individually.

### Fixed native replay

To control for variable motion and callback cadence, the two release binaries
also ran the same 21-second soak schedule back to back per table. The first
build alternated by table. Both runs reproduced all 7,410 recorded samples,
including timer deadlines, handler counts and visual state. The totals below
combine the native event, tick timer and game sync plus new frame clocks
over 21,000 ticks and 1,235 simulated frames. They exclude replay hashing.
These are CPU totals for the native workload, independent of browser pacing.

| Table | Before (ms) | After (ms) | Reduction |
| --- | ---: | ---: | ---: |
| Apollo 13 | 594.26 | 539.13 | 9.3% |
| Attack from Mars | 162.80 | 105.04 | 35.5% |
| Circus | 655.96 | 555.80 | 15.3% |
| F-14 Tomcat VPW Mod | 570.97 | 456.96 | 20.0% |
| Medieval Madness | 548.29 | 423.85 | 22.7% |
| Terminator 2 | 354.82 | 271.32 | 23.5% |

## Third experiment — materials, lighting and transparency

The baseline is `c1fe619`. Both builds use the same graphics settings, assets,
physics, scripts and firmware. The CPU marks each live diffuse bulb's reach
along 16 columns and 32 rows in playfield coordinates. This adds 192 bytes to
the frame uniform, independent of resolution. A fragment intersects two masks
and visits candidates in ascending slot order. A cell may include extra lights.
The original 3D distance, attenuation and cutoff still decide the contribution.
The full highlight list and the bounce from all lit bulbs remain intact.

Glossy and clearcoat layers share the environment coordinates. A flasher
samples only the pictures selected by its uniform mode, before alpha tests.
Depth-sorted transparent geometry and lamp segments can share one draw only
when bindings match and index ranges are consecutive in the final order.

### Browser measurements

Chrome 159 ran the same bundles at 1280 × 720 with 4× MSAA, perspective
camera and adaptive resolution disabled. The first before/after comparison
recorded 25,278 frames and 3,877 completed GPU queries across attract and
launch. Each table launched on the same attempt in both builds. The following
means are in ms during launch and alternating flipper input.

| Table | Scene GPU | Total GPU | CPU submission | Frame interval | P95 interval |
| --- | ---: | ---: | ---: | ---: | ---: |
| Apollo 13 | 0.848 → 0.970 | 1.580 → 1.776 | 0.434 → 0.424 | 6.067 → 6.066 | 6.2 → 6.1 |
| Attack from Mars | 0.375 → 0.561 | 0.713 → 1.046 | 0.219 → 0.183 | 6.067 → 6.066 | 6.1 → 6.2 |
| Circus | 1.145 → 1.247 | 1.449 → 1.512 | 0.314 → 0.256 | 6.187 → 6.133 | 6.2 → 6.2 |
| F-14 Tomcat VPW Mod | 0.715 → 0.897 | 1.152 → 1.478 | 0.378 → 0.376 | 6.100 → 6.119 | 6.2 → 6.2 |
| Medieval Madness | 1.498 → 1.129 | 1.740 → 1.369 | 0.423 → 0.339 | 6.973 → 6.327 | 12.2 → 6.2 |
| Terminator 2 | 0.927 → 1.009 | 1.404 → 1.554 | 0.317 → 0.319 | 6.143 → 6.148 | 6.1 → 6.2 |

Each table carries equal weight. Submission fell from 0.348 to 0.316 ms.
The mean frame interval fell from 6.256 to 6.143 ms, largely due to Medieval
Madness, where CPU work also fell from 5.005 to 4.112 ms. Scene time rose
from 0.918 to 0.969 ms and total GPU time rose from 1.340 to 1.456 ms.
Even the unchanged post pass varied from 0.254 to 0.277 ms. These runs
alone cannot establish a GPU speedup.

A second candidate run used the exact same WASM and the same launch attempts.
It recorded another 12,697 frames and 1,909 GPU queries. Compare the repeat
below with the first run above to see the spread at this display rate.

| Table | Repeat scene GPU | Repeat total GPU | Repeat frame interval | Repeat P95 interval |
| --- | ---: | ---: | ---: | ---: |
| Apollo 13 | 0.589 | 0.892 | 6.071 | 6.2 |
| Attack from Mars | 0.461 | 0.839 | 6.067 | 6.2 |
| Circus | 0.930 | 1.307 | 6.414 | 6.2 |
| F-14 Tomcat VPW Mod | 0.732 | 1.288 | 6.179 | 6.2 |
| Medieval Madness | 1.445 | 1.657 | 7.327 | 12.2 |
| Terminator 2 | 0.752 | 1.532 | 6.071 | 6.2 |

Repeat means were 0.818 ms for the scene, 1.253 ms for the GPU, 0.417 ms
for CPU submission and 6.355 ms between frames. The direction of each mean
changed relative to baseline. Attack from Mars and F-14 used more scene time
in both candidate runs. Medieval Madness used less scene time in both. Treat
the web performance result as inconclusive. A future test should interleave
both WASM builds on fixed game states and record GPU clocks where available.

### Visual comparison

The paired native test uses a 720 × 1280 target with 4× MSAA. It compares
every RGBA channel at three fixed ball positions with authored lighting and
again with all lamp states set to one. Each timed batch follows ten warmup
frames and waits for GPU completion after every submission. This measures
offscreen render wall time, including CPU work and synchronization. The
separate browser test runs the ROM and scripts with real-time inputs.
All 36 reference pairs matched exactly. Switching lamp state changed visible
pixels on every table. Live browser captures remain sensitive to input timing.

The authored column shows the median of three 300-frame batches per build.
The all-lit column shows one 300-frame stress batch per build. The RTX 3080
used Vulkan for both builds. Times are ms per frame.

| Table | Authored lights | All lights on |
| --- | ---: | ---: |
| Apollo 13 | 1.325 → 1.181 | 1.377 → 1.240 |
| Attack from Mars | 0.780 → 0.788 | 0.869 → 0.917 |
| Circus | 1.346 → 1.062 | 1.115 → 1.180 |
| F-14 Tomcat VPW Mod | 1.673 → 1.673 | 1.511 → 1.763 |
| Medieval Madness | 2.240 → 2.583 | 2.201 → 2.214 |
| Terminator 2 | 1.068 → 1.046 | 1.351 → 1.296 |

Apollo 13 improved in every pair. Circus had a 2.871 ms candidate outlier,
followed by 1.049 and 1.062 ms. The mean of the six authored medians moved
from 1.405 to 1.389 ms. This difference is small compared with the run-to-run
variation. Medieval Madness had zero active lights in the authored setup,
so its timing cannot demonstrate a saving from spatial filtering.

Two longer Medieval Madness batches of 3,000 frames each, in opposite
build order, measured 2.335 → 2.510 ms and 2.323 → 2.353 ms. The candidate
was slower in all five authored pairs on this table. Profile the zero-light
material path and isolate batching from shader changes before rollout.

The [follow-up shader trials](shader-trials.md) use timestamps on the same
device and table to separate GPU execution from full-frame wall time.
The [overdraw experiment](overdraw.md) uses the resulting build as its baseline.

## Reproduce a run

Build the release player with the project's WASM toolchain. Use the same
browser, power mode, adapter, viewport, display rate, clean browser context,
bundle files and build flags for both runs. Keep the computer idle while recording.
Set a new output directory for each run. The opt-in suite uses the Vite development
server with release WASM. Run one worker at a time.

```powershell
cargo build --locked --release -p vpw-player --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir web/src/wasm target/wasm32-unknown-unknown/release/vpw_player.wasm
cargo build --locked --release -p vpw-render --example renderbench -p vpw-game --example soak
$tables = Get-ChildItem "$HOME/vpinball/tables" -Filter *.vpb |
    Where-Object { $_.Name -match '^(Attack from Mars|F-14.*VPW Mod|Apollo 13|Circus|Terminator 2.*Bigus|Medieval Madness)' } |
    Sort-Object Length
$env:VPW_FRAME_TABLES = $tables.FullName -join '|'
$env:VPW_BROWSER_CHANNEL = 'chrome'
$env:VPW_FRAME_REVISION = git rev-parse HEAD
$run = 'baseline'
$env:VPW_FRAME_OUTPUT = "../target/frame-budget/$run"
npm --prefix web test -- frame-budget.spec.ts --workers=1 --reporter=line
Copy-Item -LiteralPath target/release/examples/renderbench.exe -Destination "target/frame-budget/$run/renderbench.exe"
$env:VPW_REFERENCE_DIR = "target/frame-budget/$run/reference"
$env:VPW_PHYSPROF = '1'
foreach ($table in $tables) {
    $stem = "target/frame-budget/$run/" + $table.BaseName
    & target/release/examples/soak.exe $table.FullName . 21 2>&1 | Out-File -LiteralPath "$stem.physics.log"
    & target/release/examples/renderbench.exe $table.FullName 160 2>&1 | Out-File -LiteralPath "$stem.render.log"
}
Remove-Item Env:VPW_PHYSPROF
$env:VPW_SCRIPT_TRACE = '1'
foreach ($table in $tables) {
    $stem = "target/frame-budget/$run/" + $table.BaseName
    & target/release/examples/soak.exe $table.FullName . 21 | Out-File -LiteralPath "$stem.trace"
}
Remove-Item Env:VPW_SCRIPT_TRACE
cargo test --locked -p vpw-game --test render_indices -- --ignored --nocapture
python tools/frame_budget.py "target/frame-budget/$run"
```

For a dirty checkout supply a descriptive revision label. Repeat after a single
change with `$run = 'candidate'`. To compare both captures and require identical
RGBA pixels, run the following with Pillow installed.

```powershell
python tools/frame_budget.py target/frame-budget/candidate --baseline target/frame-budget/baseline --check-images --check-replays
python tools/test_frame_budget.py
```

For the shader experiment, archive the release renderer in each run directory
before switching builds. Keep `VPW_FRAME_TABLES` set. The following commands
use the browser captures and check both sets of native references independently
of soak logs. Each native pair runs on the same adapter. Consecutive tables and
rounds alternate the order of the executables.

```powershell
python tools/frame_budget.py target/frame-budget/candidate --baseline target/frame-budget/baseline
python tools/compare_shaders.py target/frame-budget/baseline target/frame-budget/candidate --frames 300
foreach ($round in 2,3) {
    python tools/compare_shaders.py target/frame-budget/baseline target/frame-budget/candidate --frames 300 --lights authored --round $round
}
$env:VPW_FRAME_TABLES = ($tables | Where-Object Name -Like 'Medieval Madness*').FullName
foreach ($round in 4,5) {
    python tools/compare_shaders.py target/frame-budget/baseline target/frame-budget/candidate --frames 3000 --lights authored --round $round
}
$env:VPW_FRAME_TABLES = $tables.FullName -join '|'
```

The report writes `summary.csv` and, when comparing, `comparison.html`. A
negative time delta is an improvement. The charts average 100 ms windows.
Local captures and logs live under the ignored `target/frame-budget` directory.
Use `VPW_FRAME_WIDTH` and `VPW_FRAME_HEIGHT` to measure other sizes. A phone-sized
viewport on a desktop still uses the desktop GPU.

## Measurement boundaries

- Load one bundle and its embedded ROM per context. Use the perspective camera
  and full resolution with adaptive scaling disabled. Warm up 6.5 seconds,
  capture 5 seconds of exhibition, insert credits, start, then measure a
  1.1-second plunger hold and twelve alternating flipper presses. Retry up
  to three times. Require ten moving samples and a Y span of 500 table units.
  This measures an active window. Multiple balls can contribute to the span.
  It does not prove a score, a full game, or identical trajectories.
- The bounded Rust capture holds up to 8,192 callbacks and serializes after
  recording. Frame intervals use successive animation timestamps on successful
  render submissions, including intervening dropped callbacks. This is a proxy
  for pacing. It cannot measure physical scanout. FPS is 1000 divided by the
  mean interval. P95 and P99 use nearest ranks. The 60 Hz miss counter allows
  0.1 ms of timer rounding. Keep raw intervals even when simulation catch-up is capped.
- CPU columns average measured wall time per callback. Physics times
  `Engine::step`. Board includes firmware and mixing its output. Other step
  time includes event handlers, timers, script synchronization, animation,
  control and telemetry work. Sync includes lamps, parts, backglass and display.
  Render CPU includes command encoding, overlay setup and submission. Inspect
  aggregate tick timings because individual WASM clock reads are quantized.
- GPU samples come from asynchronous WebGPU timestamps, at most once per
  six submissions. Count each completed result once. A sample belongs to
  an earlier submission, so compare distributions. Missing timestamp support
  gives blank columns. Total spans the first timed pass through presentation
  composition, excluding the later UI pass. Transmission work and gaps explain
  time outside the three buckets. CPU and GPU overlap. Never sum them as frame time.
- Before drawing conclusions, check motion share, attempt, ticks per second,
  browser and revision. The comparison rejects mismatched bundle digests,
  ROMs, profiles, scene sizes, MSAA and transient modes. For small changes use
  repeated alternating baseline and candidate runs and inspect their spread.
  One pass cannot establish significance, sustained thermal behavior or mobile cost.

## Rendering audit

| Stage | Current work | Experiment and quality check |
| --- | --- | --- |
| Geometry and materials | `material.wgsl` samples the albedo, handles emissive and additive paths early, applies alpha cutouts, normal correction, derivatives, two direct lights, irradiance, glossy environment and clearcoat when needed. | Profile overdraw and material groups separately. Preserve derivative uniformity and test transparent cutouts under browser validation. |
| General illumination | Spatial masks filter up to 32 diffuse lights. Baked lamps still participate in highlights. The CPU excludes trailing zero-level baked layers. | Check sparse and dense light coverage, group fades and cell boundaries. |
| Lights, flashers and score | `light.wgsl` includes halos, classic lights and textured inserts. `flasher.wgsl` uses zero to two pictures by mode and 13 samples for its DMD effect. Shadows visit up to eight ball slots. | Measure projected coverage. Protect additive alpha, shadow edges and DMD legibility. |
| Transparency | `pass/transparency.rs` stably sorts layers by depth and coalesces compatible adjacent draws. | Measure allocation and sort cost. Reordering by material could change occlusion on baked tables. |
| Reflections | A half-width, half-height mirrored pass supports full, partial and reused draws. The receiver uses an explicit-LOD lookup. Transmission has a separate cache. | Correlate invalidations with dynamic parts and lamp changes. Use `renderbench table.vpb 160 --compare-reflection` on tables with reflection strength enabled. |
| Post | Quarter-width and quarter-height bloom uses four cutoff taps and two 20-tap passes. Narrow transmission blur uses ten taps per direction. Full-resolution AO reads center depth, four neighbors and eight offsets before tone mapping. | Measure AO, bloom and transmission independently on the target GPU. Match HDR highlights, exposure and silhouettes. Bucket times alone cannot identify the cost of an individual shader. |

## Physics audit

The fixed step advances 1,000 times per simulated second. A callback can
execute multiple ticks. Slower rendering increases work per callback, so
compare ticks per second as well as milliseconds. Each tick updates velocity
and movers. Each collision subcycle clips time to flipper stops and earlier
hits, scans ball pairs, unbounded surfaces, and candidates from the flat
quadtree. The broadphase box extends by speed plus ball radius and a margin on
all axes. The engine reuses candidate and contact vectors. Locked balls skip
their own collision search. The profile controls contact accumulation, cabinet
acceleration and resting spin. Trigger animation and crossings, kicker settlement
and bumper rings run after movement. Event order affects script decisions.

The separate 21-second native stress schedule deliberately introduces balls.
It is useful for collision counters, not a substitute for browser gameplay.
The busiest one-second windows contained 1,493,675 candidate visits on Circus
and 15,000 quadtree queries on Attack from Mars. The former suggests broad
bounds intersecting dense geometry. The latter warrants tracing repeated
short contact subcycles. Count candidates by owner and subcycle before
changing the tree. Validate any physics experiment with identical replay
inputs, ordered collision and switch events, drain times and ball trajectories.
Keep the fixed step, tolerances, candidate order and tie handling intact.

## Visual controls

The native soak replay records the cumulative number of part handlers,
armed timer deadlines, ball positions and visibility, lamp levels, drop offsets,
flashers, moving part transforms, image overrides and material parameters every
17 ticks. Run both sides with the same Rust toolchain and platform. The
digests use Rust's local default hasher and are intended for paired runs.
Each 21-second replay yields 1,235 samples. These are sampled inputs to
rendering. They cannot detect every transient between samples or prove
equality of every live browser pixel.

Browser PNGs capture live scenes after each window. ROM timing and input
delivery vary between runs, so use those images for inspection. For automated
comparisons, `renderbench` uses the profile-aware VPB loader and renders
three fixed ball placements at 720 × 1280 before timing. Those native images
exercise the renderer with authored lights and static parts, independently of
the script runtime. The separate index parity test compares object identity
against the old linear search for every source slot. The shader comparison also
covers full lamp levels. Intermediate fades and animated script states still
need separate tests.
