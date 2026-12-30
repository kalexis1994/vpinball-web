# Scripted FlexDMD displays

Import the original table ZIP through Settings → Content. Keep the VPX and its
sibling project directory together.

```
Tables/Example.vpx
Tables/example.FlexDMD/intro.gif
Tables/example.FlexDMD/fonts/score.fnt
Tables/example.FlexDMD/fonts/score.png
Tables/Another.vpx
Tables/another.UltraDMD/movie.mp4
```

A previous import of just the VPX needs the complete ZIP imported again. The
browser stores the project alongside the table in IndexedDB and transfers it
at load time. The import limit is 128 MiB across 16,384 entries, with a
32 MiB limit per file. No table media ships with the player.

## Implementation and reference

The reference is Visual Pinball revision `8e216d8c`, under
`plugins/flexdmd`. The Rust implementation lives in `crates/vpw-game/src/flex_dmd`.
Its stage and typed recursive lookups follow the legacy Group behavior.
Label measurement uses single-page text BMFont descriptors. Actor positions
use the nine Layout anchors. GIF frame delays and visibility actions advance
with simulation time. The player sends changed frames to the score surface
and the cabinet.

The actor API includes groups, labels, frames, static images, animated GIFs,
image sequences and wait, show, repeat and move actions. The renderer supports
RGB and tinted two-bit and four-bit grayscale.

## Fonts

The seven `FlexDMD.Resources.udmd-*` faces ship with their original descriptors
and bitmap pages. See [font provenance and license](../crates/vpw-game/assets/flexdmd/README.md).
The browser build emits the license in `licenses/flexdmd.txt`. The additional
faces `teeny_tiny_pixls-5`, `bm_army-12` and `zx_spectrum-7` use local BMFont
files from the project folder if supplied. If absent, they fall back to the
closest bundled face or the project's `tiny3by5` font.

## UltraDMD and video

Both `CreateObject("UltraDMD.DMDObject")` and `FlexDMD.NewUltraDMD` use the
Rust scene queue. It supports static text, up to four scores, one- and
two-line scenes, marquee text, scrolling credits, registered media, fades,
scroll transitions, modification and cancellation by ID. A negative hold
time keeps a scene active until cancellation. Times are measured in simulated
milliseconds. Like the VPX plugin, zoom transition codes have no effect.
Windows registry settings and physical DMD output are outside this player.

The ZIP importer accepts MP4, M4V, WebM, MOV and OGV. Playback depends on
browser codec support. As in the original video actor, only picture frames
are used. Rust requests up to four active streams and handles the playback
clock, loop, speed, pause, seek, stretching and clipping. The browser
decodes local blobs and uploads RGBA frames limited to 512 pixels on the
longer axis. Video length becomes available after the first decoded frame.
GIFs and image sequences are handled entirely in Rust. Native applications
can implement the same decoder interface using `video_requests`,
`video_bytes` and `video_frame`.

## Browser regression

Run after building the web WASM bindings. The opt-in test uses the original
Game of Thrones LE VPW 1.2.1 ZIP. That edition uses scripted rules and a
FlexDMD project. Its DOF identifier does not require a PinMAME ROM.

```powershell
$env:VPW_BROWSER_CHANNEL = 'chrome'
$env:VPW_GOT_ZIP = 'C:\Tables\Game of Thrones LE (Stern 2015) VPW 1.2.1.vpx.zip'
npm --prefix web test -- flex-dmd.spec --workers=1
```

The test imports through the library and uses keyboard input. It records
script state, visible label text, lit pixel counts and changed display frames
in `target/scripted-tables/got-game.json`. Screenshots in that directory
cover attract mode, scoring and the end of the game. Scores and scenes
vary with game time and the ball path.

### UltraDMD on Total Nuclear Annihilation

TNA VPW 2.3 ships with `UseUltraDMD = 0`. The optional full-game regression
uses Python to enable that switch in a temporary ZIP and deletes the copy
after import. It leaves the original download and PinUp settings unchanged.
PinUp occupies the HUD, so the test reads the separate UltraDMD pixel
buffer and checks score text against the live script, reactor and ball
labels, bonus scenes and the return to GAME OVER.

```powershell
$env:VPW_BROWSER_CHANNEL = 'chrome'
$env:VPW_TNA_ZIP = 'C:\Tables\Total Nuclear Annihilation (Spooky 2017) VPW v2.3.zip'
$env:VPW_TNA_ULTRA = '1'
$env:VPW_FULL_GAME = '1'
npm --prefix web test -- scripted-tables.spec -g tna
```

Set `VPW_TNA_PACK` to the separate PuP pack ZIP to exercise both displays
at once. TNA routes video through PinUp and uses UltraDMD for text and scores.

### One Punch Man and Nirvana

One Punch Man uses the `Diablo.UltraDMD` folder and references Windows
Media video. Prepare a separate import ZIP with Python and FFmpeg (libvpx).
The helper transcodes the picture track of each DMD WMV to a WebM companion
such as `start.wmv.webm`. Rust resolves the original filename from VBScript.
The VPX itself stays byte-identical. Existing output files are never replaced.
Pass `--ffmpeg` with the executable path if needed.

Nirvana uses PNG images from `NIRVANA.UltraDMD`. Use the original table ZIP
for this regression. The separate PuP pack is outside the UltraDMD test.

```powershell
python tools/prepare_dmd_videos.py "$HOME/Downloads/One Punch Man Pinball.zip" target/one-punch-browser.zip
$env:VPW_OPM_ZIP = (Resolve-Path target/one-punch-browser.zip).Path
$env:VPW_NIRVANA_ZIP = "$HOME/Downloads/NIRVANA-TABLE.zip"
$env:VPW_BROWSER_CHANNEL = 'chrome'
npm --prefix web test -- ultra-tables.spec
```

The browser tests wait for attract mode before inserting credits, sample
live balls and scores during all three turns, and check the final script
state. Evidence is written to `target/scripted-tables`.

### UltraDMD video

For video testing, generate the original blank VPX fixture with Rust. The
test uses Chrome MediaRecorder and Python's standard zipfile module to create
short local clips with alternating colors. It checks the composited DMD,
pause and resume, cancellation and the two-player scoreboard.

```powershell
cargo test -p vpw-game --test ultra_display -- --include-ignored
$env:VPW_BROWSER_CHANNEL = 'chrome'
$env:VPW_ULTRA_VIDEO = '1'
npm --prefix web test -- ultra-video.spec --workers=1
```
