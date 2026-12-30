# Overdraw and transparent layers

The baseline is `bfb90e3`. This comparison holds resolution, MSAA, shading
quality and sort order fixed. The renderer has three different cases to
handle before skipping a pixel.

* A material writing depth can still hide geometry even at zero coverage.
  Both opaque draws and depth-masked transparent primitives retain that
  behavior. On the read-only depth path the shader evaluates the original
  edge opacity and script multiplier before discarding exact zero coverage.
  Texture derivatives and the reflection sweep run before that divergence.
* The dedicated additive atlas shader samples coverage, skips transparent
  or black contributions and evaluates ball shadows only for the remaining
  texels. A black additive tint can skip a complete draw. Black painted or
  absorbing glass can still darken the surface below it.
* Flashers apply their texture tests and combine filters before checking
  coverage. Both pictures can affect the result. A transparent display skips
  the 13-tap dot filter without changing display ownership. The classic halo
  and transmission paths skip fragments outside a positive falloff radius.
  Textured inserts retain the artwork outside the disc and modulated bulbs
  retain their minimum falloff.

## Lamp uploads

Lights retain their previous 64-byte rows, one active flag per lamp and the
last assembled index vector. A table upload clears the cache. The CPU checks
for changes when a lamp changes, a forced bake overrides the levels or the
room setting changes. One texture write spans the first through last changed
row. An isolated fade on a 443-light table sends 64 bytes instead of 28,352.
If the active set is unchanged, the existing index buffer and segment order
remain valid. The transmitted-light key still tracks tint and intensity.

This trades a small CPU cache for fewer queue writes. Index bytes below
describe the payload of a full index upload for one unchanged reference
frame. They do not measure physical memory traffic or savings on frames
where lamps switch. No hardware overdraw counter was sampled.

## Measurement protocol

The browser and native checks answer different questions. The Chrome test
loads each VPB and runs its firmware and scripts during attract mode, launch
and alternating flipper inputs. The fixed benchmark renders one uploaded
scene at 720 × 1280 on Vulkan. It rotates six shader sets, with 18 warmup
frames and 96 measured frames per block. Each block yields 16 scene
timestamps. Medieval Madness runs 18 rounds, the other tables 12 each.
The native variants share the revised Rust submission path. This isolates
the shader changes from the upload cache.

To reproduce, use the release builds and table selection in
[Frame budget](frame-budget.md). Prepare `baseline` and `control` directories
with the three WGSL files from `bfb90e3` and a `candidate` directory with the
new files. For `light`, `flasher` and `material`, replace only that file in
a copy of the baseline. Follow the [trial instructions](shader-trials.md#running-a-trial)
with the round counts above. Compare fixed RGBA renders in both lighting
modes in addition to the on-device checks in each trial.

## Fixed GPU results

The native pass ran on the RTX 3080 with Vulkan and 4× MSAA. Values are
medians of block means in ms. The control is another copy of the baseline
WGSL. Wins are paired by round. Each table contributes equally to the mean.

| Table | Baseline | Revised | Faster rounds | Reusable index bytes |
| --- | ---: | ---: | ---: | ---: |
| Apollo 13 | 0.6550 | 0.6488 | 12/12 | 213,348 |
| Attack from Mars | 0.4074 | 0.4019 | 11/12 | 11,304 |
| Circus | 0.6256 | 0.5950 | 12/12 | 1,968 |
| F-14 Tomcat VPW Mod | 0.6445 | 0.6360 | 12/12 | 67,944 |
| Medieval Madness | 1.5266 | 1.3707 | 18/18 | 0 |
| Terminator 2 | 0.5873 | 0.5824 | 9/12 | 20,580 |
| Mean | 0.7411 | 0.7058 | 74/78 | |

The mean scene GPU time decreased by 4.76%. The largest effect came from
Medieval Madness at 10.21%. Its two lamps were off and its lamp index payload
was already empty. The timing difference in that pass comes primarily from
the material shader.

Each delta below is the median of paired differences against the baseline
in ms. Negative values indicate a saving. The single-module tests substitute
one WGSL file at a time. The modules can interact, so their deltas are not
additive.

| Table | Material | Flasher | Light | Combined | Control |
| --- | ---: | ---: | ---: | ---: | ---: |
| Apollo 13 | −0.00634 | −0.00074 | +0.00006 | −0.00723 | −0.00045 |
| Attack from Mars | −0.01446 | −0.00042 | −0.00134 | −0.01475 | +0.00022 |
| Circus | −0.02947 | −0.00099 | +0.00010 | −0.03024 | −0.00074 |
| F-14 Tomcat VPW Mod | −0.00614 | −0.00218 | +0.00019 | −0.00851 | −0.00035 |
| Medieval Madness | −0.15549 | +0.00118 | +0.00134 | −0.15622 | +0.00035 |
| Terminator 2 | −0.01568 | +0.01264 | +0.00125 | −0.00381 | +0.00045 |

The flasher change added 0.01264 ms on Terminator 2 in isolation. Most of
the other changes outside the material path were small. Recheck the flasher
path on tiled hardware, where discard and destination blending can have
different costs.

The candidate matched all 36 archived RGBA images from `bfb90e3` exactly.
This covers three ball positions with authored lighting and all lamps on
for each table. Every individual shader trial also passed its three reference
checks. Live script states and phone GPU output are outside that pixel test.

## Browser results

Chrome 159 ran the embedded ROMs on Windows with the same RTX 3080, 1280 ×
720 perspective scene, 4× MSAA and adaptive resolution off. The baseline
and first candidate run used the same table order. The second candidate run
reversed it. All 18 tests passed with matching bundle hashes, firmware,
quality settings and launch attempt counts. The captures cover 38,126
frames and 5,779 GPU samples across attract and launch. These tests cover
launch and alternating flipper inputs rather than full games.

The figures below are launch means in ms. Frame intervals include the
display cadence. GPU scene timestamps cover the scene pass alone.

| Table | Frame before | Frame after | Frame repeat | Scene before | Scene after | Scene repeat |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Apollo 13 | 6.076 | 6.067 | 6.067 | 0.619 | 0.599 | 0.892 |
| Attack from Mars | 6.066 | 6.081 | 6.067 | 0.402 | 0.415 | 0.377 |
| Circus | 6.138 | 6.227 | 6.114 | 0.872 | 0.684 | 1.302 |
| F-14 Tomcat VPW Mod | 6.119 | 6.923 | 6.105 | 0.500 | 1.044 | 0.810 |
| Medieval Madness | 6.245 | 6.117 | 6.112 | 0.917 | 0.784 | 1.252 |
| Terminator 2 | 6.071 | 6.067 | 6.076 | 0.614 | 1.156 | 1.061 |
| Mean | 6.119 | 6.247 | 6.090 | 0.654 | 0.780 | 0.949 |

F-14's P95 interval went from 6.2 to 12.1 and back to 6.2 ms. Its CPU
work changed from 2.888 to 4.718 and 2.677 ms. F-14 and Terminator 2 both
measured higher scene GPU time on both browser runs. The unchanged post
pass also varied across the six tables, averaging 0.161, 0.203 and 0.283 ms.
The fixed GPU gain does not establish a repeatable increase in browser FPS.
Prioritize an interleaved WebGPU replay on these two tables before rollout.
