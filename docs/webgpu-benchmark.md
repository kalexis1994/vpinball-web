# Paused WebGPU benchmark

## Phone workflow

Open the player over HTTPS, import a bundle, launch the table and pause at
a scene of interest. Tap **GPU benchmark** in the pause menu. Leave the
phone in the same orientation and keep the page visible. Read the two
times below the buttons. Lower is better. Repeat twice without resuming
to check the spread. Resume to return to the game.

* **Before** uses the material, light and flasher shaders from `bfb90e3`.
  **Now** uses the shaders shipped with this player. Both use the current
  Rust draw code. The three files in `crates/vpw-render/fixtures/bfb90e3`
  are frozen test inputs. When changing the baseline, snapshot a compatible
  revision and update the reference in the report and browser assertion.
* **GPU** means hardware timestamps around the scene render pass. **Submit +
  wait** means time from queue submission to the readback callback divided
  by five. This includes browser scheduling. Keep the two sources separate.
* The size shown is the actual scene resolution. Keep camera, graphics,
  resolution, orientation and temperature comparable. Disable adaptive
  resolution for comparisons between sessions. WebGL and flat rendering
  cannot run this test.
* **Pixels match** means that the two comparison images were identical.
  A count with **+/-1** reports isolated single-level differences. Discard
  a run marked **Image mismatch** or **Scene changed**. If a lighting bake
  finishes or the viewport changes, start a new comparison.

## Scope

The game remains paused. The renderer reuses its uploaded table, uniforms,
lamp state, ball transforms, shadow inputs, camera, transmission map,
reflection textures, MSAA and HDR targets. Only compatible pipeline handles
are exchanged. They are restored before submission. No shader compilation,
physics, ROM execution, UI, reflections pass, transmission pass, post effects
or image readback enters the scene timestamps. A timing gain here cannot
be converted directly to an FPS gain.

The input is deterministic within the paused comparison. A separate launch
may reach a different script or lamp state. Clocks, browser scheduling and
thermal throttling can change on the same device.

The benchmark renders the reference and current scenes through bloom and
the production composite into an offscreen sRGB target at surface size.
It compares all four channels of every pixel, excluding row padding and
the pause overlay. A third image repeats the current shader after timing
to check for drift. A constant image fails. Each comparison allows at most
one level per channel on at most 0.01% of output pixels. This bound was
chosen after repeated identical draws in Attack from Mars differed by
one level on one to three pixels out of 921,600. The JSON preserves
the exact counts and maximum changes for both checks.

The test warms up two pairs and measures twelve more, alternating which
variant goes first. With timestamp queries each submission contains five
interleaved draws of each variant. Each draw has a separate timestamp
interval. There is one outstanding asynchronous map. Without queries each
side has its own submission and completion fence. The displayed time is
the median of the twelve block means. Averaging five draws per block
reduces the effect of coarse timestamps. The desktop test observed
65,536 ns steps.

## Reproduction

Use an empty output directory per run. Run these commands in PowerShell
from the repository root.

```powershell
cargo build --locked --release -p vpw-player --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir web/src/wasm target/wasm32-unknown-unknown/release/vpw_player.wasm
$tables = Get-ChildItem "$HOME/vpinball/tables" -Filter *.vpb |
    Where-Object { $_.Name -match '^(Attack from Mars|F-14.*VPW Mod|Apollo 13|Circus|Terminator 2.*Bigus|Medieval Madness)' } |
    Sort-Object Length
$env:VPW_FRAME_TABLES = $tables.FullName -join '|'
$env:VPW_BROWSER_CHANNEL = 'chrome'
$env:VPW_SHADER_BENCHMARK = '1'
$env:VPW_FRAME_OUTPUT = '../target/frame-budget/webgpu-interleaved'
npm --prefix web test -- frame-budget.spec.ts --workers=1
python tools/webgpu_trials.py target/frame-budget/webgpu-interleaved
python tools/frame_budget.py target/frame-budget/webgpu-interleaved
$env:VPW_MOBILE_BENCHMARK = $tables[0].FullName
npm --prefix web test -- mobile-benchmark.spec.ts --workers=1
```

The browser test starts the embedded ROM, waits for any pending GI bake,
captures attract mode, inserts
credits, starts and launches a ball, and alternates flipper inputs. Launch
requires ten moving samples and at least 500 units of travel. After each
capture it activates the pause button and runs three comparisons before
resuming with the same ROM. Each phase yields 36 measured pairs. The
mobile test uses a touch viewport and a second run that simulates a browser
rejecting optional timestamps. Neither test requires an external ROM path.

`shaders.csv` reports the median of three displayed times per side and the
median of all 36 within-pair differences. Those statistics can disagree
when clocks change. Use the paired differences and win counts to interpret
small movements. Open `shaders.html` to inspect the paired measurements for
each run. `summary.csv` describes the live frame captures separately.

## First interleaved run

Chrome 159.0.8154.113 on Windows, RTX 3080, perspective, 1280 × 720,
4× MSAA, physics 10.8 and adaptive resolution off. Reference shaders came
from `bfb90e3`, current shaders from `d37d728`. All six bundles passed.
The 36 comparisons contain 432 measured pairs, with 4,320 timed draws.
The live windows separately recorded 12,626 frames and 1,874 GPU samples.
Attack from Mars, Terminator 2 and Medieval Madness required a second
launch attempt to meet the movement criterion.

Values are milliseconds. The paired column is the median of the 36
current-minus-reference differences after launch. Live intervals include
the browser's display cadence with current shaders.

| Table | ROM | Attract before → now | Launch before → now | Paired | Faster pairs | Live interval |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Apollo 13 | apollo13 | 0.6947 → 0.6816 | 0.5767 → 0.5636 | −0.0066 | 18/36 | 6.10 |
| Attack from Mars Classic | afm_113b | 0.1442 → 0.1507 | 0.3277 → 0.3277 | 0.0000 | 13/36 | 6.09 |
| Circus VLM | circus7 | 0.4850 → 0.4588 | 0.7864 → 0.7471 | −0.0459 | 23/36 | 6.20 |
| F-14 Tomcat VPW Mod | f14_l1 | 0.4588 → 0.4588 | 0.5898 → 0.5898 | 0.0000 | 17/36 | 6.61 |
| Medieval Madness | mm_109b | 0.8520 → 0.7143 | 1.2255 → 0.9699 | −0.1573 | 34/36 | 7.41 |
| Terminator 2 Bigus Mod | t2_l8 | 0.5833 → 0.5636 | 0.5898 → 0.5898 | −0.0131 | 19/36 | 6.07 |

The equal-weight mean of the launch medians fell from 0.6827 to 0.6313 ms
(7.52%). Medieval Madness accounts for most of the difference. Its improvement
was consistent across both phases. The smaller movements on Apollo 13,
Attack from Mars and Terminator 2 need more samples before drawing conclusions.
The earlier large browser regressions on F-14 and Terminator 2 did not
reappear in the paired scene timings. F-14 and Medieval Madness still had
live CPU work at P95 of 7.8 and 9.7 ms, above the 6.06 ms display interval
at 165 Hz.

Every comparison passed the visual bound. Medieval Madness had the largest
differences, up to 65 pixels in A/B and 43 pixels in the repeat control
across the two phases. The largest change was one level out of 255. F-14
matched exactly throughout. The touch tests on Attack from Mars passed
at 412 × 915 CSS pixels and 2× density, including cancellation, resuming
and simulated timestamp rejection. These measurements are from the desktop
GPU. Physical Samsung performance remains unmeasured.
