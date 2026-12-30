# Isolating shader costs

## Medieval Madness

The [previous comparison](frame-budget.md) found a slowdown in five native
wall-time pairs. Those timings include CPU work, command submission, render
passes and a GPU wait on every frame. Each executable loaded the table in a
separate process. The 300-frame medians differed by 0.343 ms and the longer
pairs by 0.175 and 0.030 ms.

The new test loads the table once, keeps the same device, textures, geometry
and bind groups and swaps only compatible render pipelines. It times the main
scene with GPU timestamps. This holds Rust draw batching and light preparation
constant across shader variants. The scene timer excludes the reflection,
transmission and post passes. The wall timer includes all passes plus query
overhead. One identical copy of the baseline goes through the same rotation as
a control. It gives an indication of variation within this run.

Each of nine variants occupied every slot in the rotation once. A block has
18 warmup frames followed by 96 measured frames and 16 completed scene
timestamps. Each delta below is the median of nine within-round differences
in ms. The first column adds one change to the baseline from `c1fe619`. The
second removes that change from the previous combined shader in a separate
run. Negative values mean the tested variant was faster than its reference.

| Change | Added to baseline | Removed from combined |
| --- | ---: | ---: |
| Diffuse bulb masks | +0.0157 | +0.0004 |
| Baked layer early exits | −0.0026 | −0.0193 |
| Reused metal reflection ray | +0.0053 | +0.0120 |
| Shared environment coordinates | +0.0290 | +0.0097 |
| Flasher texture selection | +0.0225 | +0.0125 |

The full shader versus baseline measured +0.0136 and +0.0188 ms in these
two runs. The effects do not add linearly. The authored scene has two lights,
both off. The benchmark does not generate any GI atlas unless explicitly
requested. The level check inside the baked loop therefore executes zero
times in this test. A difference between these shader binaries can reflect
code generation or measurement noise. It cannot be attributed to extra
texture fetches in that loop.

In a third run of 18 rounds with 120 frames per block, the previous combined
shader was +0.0123 ms versus baseline. The identical control was +0.0117 ms.
Keeping the cabinet-height exit and omitting the per-layer check measured
−0.0041 ms versus baseline. A shader that removed GI for this static scene
measured −0.0051 ms. That diagnostic variant would be unsafe for live lights.

The revised renderer computes an exclusive upper bound once when preparing
the frame. It skips the unlit suffix of the atlas, retaining interior holes
so every level still refers to the correct texture. It preserves every nonzero
value during fades and does not depend on table names or the initial state.

## Cost of each change on all six tables

These are median paired deltas in ms from the single-change experiment.
Each column applies just one original shader change to the baseline.
The baked column includes both original early exits. The separate layer
limit experiment above isolates the revised implementation. A positive
delta means more GPU time. Differences close to zero should be treated
as inconclusive, particularly when the control varies.

| Table | Bulb masks | Baked exits | Metal ray | Environment UV | Flasher | Control |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Apollo 13 | −0.1561 | −0.0001 | +0.0003 | −0.0108 | −0.0003 | +0.0001 |
| Attack from Mars | +0.0006 | +0.0012 | +0.0013 | +0.0002 | +0.0028 | −0.0003 |
| Circus | −0.0022 | +0.0011 | −0.0003 | −0.0010 | +0.0002 | −0.0009 |
| F-14 Tomcat VPW Mod | −0.0009 | −0.0001 | −0.0007 | −0.0041 | +0.0011 | −0.0003 |
| Medieval Madness | +0.0157 | −0.0026 | +0.0053 | +0.0290 | +0.0225 | +0.0016 |
| Terminator 2 | −0.0228 | +0.0005 | −0.0004 | −0.0096 | +0.0024 | +0.0010 |

## Fixed GPU comparisons

These are medians of the mean scene GPU time per block in ms. Each block
contains 96 frames. All four shaders use the same current Rust code, including
the new layer limit. The authored runs use no generated GI atlas. "Previous"
refers to the original combined WGSL before removing the per-layer branch.
"Control" uses the same WGSL as the baseline. The final column counts the
rounds in which the revised shader beat the baseline, comparing within each
round in the same process on the RTX 3080 with Vulkan and 4× MSAA.

| Table | Baseline | Control | Previous | Revised | Faster rounds |
| --- | ---: | ---: | ---: | ---: | ---: |
| Apollo 13 | 0.902 | 0.904 | 0.690 | 0.680 | 8/8 |
| Attack from Mars | 0.420 | 0.422 | 0.421 | 0.424 | 1/8 |
| Circus | 0.679 | 0.678 | 0.686 | 0.656 | 6/8 |
| F-14 Tomcat VPW Mod | 0.712 | 0.697 | 0.741 | 0.695 | 5/8 |
| Medieval Madness | 1.624 | 1.615 | 1.695 | 1.623 | 13/20 |
| Terminator 2 | 0.624 | 0.624 | 0.596 | 0.602 | 5/8 |

The previous Medieval Madness regression did not reproduce at its original
size. The revised shader's paired delta was −0.0282 ms versus baseline,
compared with −0.0299 ms for the duplicate control. Compared directly with
the previous combined shader it won 10 of 20 rounds. This supports parity
within observed noise. The original wall-time spike remains unexplained.
Apollo 13 has the clearest gain. Attack from Mars has a small consistent
cost of about 0.004 ms. Keep that table in the next round of profiling.

In addition to comparing each shader against the embedded shader, the
revised executable matched 36 previously archived RGBA renders from
`c1fe619` pixel for pixel at 720 × 1280. The set covers three ball
positions per table under authored lighting and all lamps on. These
checks cover the Rust changes too. They do not establish equality of
every intermediate browser frame or every lamp fade.

## Browser results with the revised layer limit

Chrome 159 on the RTX 3080 ran all six embedded ROMs, with the same bundle
digests, 1280 × 720 scene, 4× MSAA, camera, physics profile and launch
attempts as the baseline. Adaptive resolution was disabled. The revised run
recorded 12,699 frames and 1,907 GPU timestamps across attract and launch.
These are launch means in ms, with each table given equal weight.

| Table | Scene GPU | Total GPU | Frame interval | CPU work |
| --- | ---: | ---: | ---: | ---: |
| Apollo 13 | 0.848 → 0.613 | 1.580 → 0.893 | 6.067 → 6.226 | 2.791 → 4.086 |
| Attack from Mars | 0.375 → 0.393 | 0.713 → 0.733 | 6.067 → 6.067 | 2.157 → 2.174 |
| Circus | 1.145 → 0.829 | 1.449 → 1.117 | 6.187 → 6.085 | 2.295 → 2.223 |
| F-14 Tomcat VPW Mod | 0.715 → 0.489 | 1.152 → 0.754 | 6.100 → 6.182 | 2.744 → 3.177 |
| Medieval Madness | 1.498 → 0.929 | 1.740 → 1.270 | 6.973 → 6.186 | 5.005 → 4.155 |
| Terminator 2 | 0.927 → 0.708 | 1.404 → 1.215 | 6.143 → 6.067 | 2.052 → 2.145 |
| Mean | 0.918 → 0.660 | 1.340 → 0.997 | 6.256 → 6.136 | 2.841 → 2.993 |

Medieval Madness recorded a 6.2 ms P95 interval, down from 12.2 ms in the
baseline. The first shader candidate recorded 6.327 and 7.327 ms mean
intervals in its two passes, with 1.129 and 1.445 ms for the scene. The
revised run used less GPU time, but the unchanged post pass also moved from
0.254 to 0.190 ms averaged across tables. The browser run includes changing
ROM state, ball motion, CPU work and GPU clock variation. It measures the
observed experience on this desktop and cannot isolate the shader saving or
predict performance on a phone. The test exercises attract, launch and
alternating flipper inputs, without playing through every ball.

## Running a trial

Use a native adapter with timestamp queries. Each child directory of the
variant root contains `material.wgsl`, `light.wgsl` and `flasher.wgsl` with
bindings compatible with the current renderer. The benchmark compares all
RGBA channels at three ball positions against the embedded shader before
timing. It stops if a variant changes a reference frame.

```powershell
cargo build --locked --release -p vpw-render --example renderbench
$root = 'target/frame-budget/local-variants'
foreach ($name in 'baseline','control','candidate') {
    $directory = "$root/$name"
    New-Item -ItemType Directory -Force -Path $directory | Out-Null
    foreach ($file in 'material.wgsl','light.wgsl','flasher.wgsl') {
        $source = "crates/vpw-render/src/$file"
        if ($name -eq 'candidate') {
            Copy-Item -LiteralPath $source -Destination $directory
        } else {
            git show "c1fe619:$source" | Set-Content -Encoding utf8NoBOM -LiteralPath "$directory/$file"
        }
    }
}
$table = (Get-ChildItem "$HOME/vpinball/tables" -Filter 'Medieval Madness*.vpb').FullName
& target/release/examples/renderbench.exe $table 96 --shader-trials $root 18 > "$root/trial.csv"
python tools/shader_trials.py "$root/trial.csv"
```

For individual changes, copy the baseline into another subdirectory and
apply just the corresponding WGSL edits. Keep function signatures and their
call sites together across the material and light modules. Use a multiple of
the variant count for the number of rounds. The summary accepts several CSV
files and an optional `--baseline` label. It validates complete paired rounds.
Compare with live ROM results separately, since the native probe freezes
script-driven changes and shares the current Rust code across variants.
