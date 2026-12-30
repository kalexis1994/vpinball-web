# Frame budget and visual regression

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
$env:VPW_REFERENCE_DIR = "target/frame-budget/$run/reference"
$env:VPW_PHYSPROF = '1'
foreach ($table in $tables) {
    $stem = "target/frame-budget/$run/" + $table.BaseName
    & target/release/examples/soak.exe $table.FullName . 21 2>&1 | Out-File -LiteralPath "$stem.physics.log"
    & target/release/examples/renderbench.exe $table.FullName 160 2>&1 | Out-File -LiteralPath "$stem.render.log"
}
cargo test --locked -p vpw-game --test render_indices -- --ignored --nocapture
python tools/frame_budget.py "target/frame-budget/$run"
```

For a dirty checkout supply a descriptive revision label. Repeat after a single
change with `$run = 'candidate'`. To compare both captures and require identical
RGBA pixels, run the following with Pillow installed.

```powershell
python tools/frame_budget.py target/frame-budget/candidate --baseline target/frame-budget/baseline --check-images
python tools/test_frame_budget.py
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
| General illumination | Up to 32 live bulbs per fragment. Baked lamps have a negative falloff marker and still participate in ball highlights. Baked playfield layers each fetch a texture and apply the live group level. | Test a compact list of diffuse contributors while retaining highlight order and group fades. Compare lit, unlit and fading inserts. |
| Lights, flashers and score | `light.wgsl` includes halos, classic lights and textured inserts. `flasher.wgsl` reads both textures before blending and uses 13 samples for its DMD effect. Shadows visit up to eight ball slots. | Measure single-texture specialization and projected coverage before branching. Protect additive alpha, shadow edges and DMD legibility. |
| Transparency | `pass/transparency.rs` collects static, moving, masked, additive, light and flasher layers, stably sorts by depth and groups adjacent sources. | Reuse temporary storage first. Reordering by material could change occlusion on baked tables. |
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

Browser PNGs capture live scenes after each window. ROM timing and input
delivery vary between runs, so use those images for inspection. For automated
comparisons, `renderbench` uses the profile-aware VPB loader and renders
three fixed ball placements at 720 × 1280 before timing. Those native images
exercise the renderer with authored lights and static parts, independently of
the script runtime. The separate index parity test compares object identity
against the old linear search for every source slot. Extend the snapshots with
table-specific lamp states and animation replays before accepting shader edits.
