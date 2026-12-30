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
UltraDMD registry preferences are table-local. The player does not access
the host registry or a physical DMD.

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

Import the original ZIPs. One Punch Man contains the table, a
`Diablo.UltraDMD` project and a nested PuP pack. For WMV, ASF, AVI, MPG and
MPEG files in a DMD project, the importer loads the single-threaded
`@ffmpeg/core` WASM module on demand. The first conversion needs access to
that asset. A disposable worker converts picture tracks sequentially to
WebM. Converted clips are stored with the table in IndexedDB and played
using the original script names. The source ZIP and VPX remain unchanged.
If a companion such as `start.wmv.webm` is already present, it takes
precedence. The optional `tools/prepare_dmd_videos.py` utility still works
for offline preparation. Codec support depends on the container contents.

For Nirvana select the table and PuP ZIPs together. Use **Next layout**
on the import review screen before **Add all**. Reimporting just the pack
lets you change the choice. The library stores one archive with the selected
configuration path. The importer reads complete groups of `screens.pup`,
`playlists.pup` and `triggers.pup`, including numbered option directories.
It never executes setup scripts. The Rust player places backglass and
topper layers in the side column and draws the scripted DMD last.
This is a single-viewport presentation with up to eight auxiliary layers.
PuP videos use the browser's native codecs.

The placement rules follow Visual Pinball's `plugins/pup/PUPManager.cpp`
and `PUPCustomPos.cpp` for the default display on the backglass.

1. An optional `displays.pup` in the selected option takes precedence over
   the pack root. The first matching backglass entry in the array or
   `Displays` collection supplies top-left `X`, `Y`, `W` and `H`. The web
   player uses a virtual 1920 × 1080 output for these pixel coordinates.
2. Without a display list, an active screen 1 can specify a percentage
   `CustomPos` on screen 2. A disabled or separate DMD remains detached.
3. For older installers that specify DMD placement in the option name
   alone, the engine checks the alpha channel of full-size still artwork
   at upload time. This additional heuristic excludes the video window
   and openings occupied by other screens. Unrecognized layouts and
   layouts without a suitable opening retain the standalone score.

Nirvana options 1, 2 and 5 embed the score. Options 3 and 4 keep it
separate, as does One Punch Man. On narrow screens the normal score
dock takes over. The DMD retains its 4:1 aspect ratio with black bars.

### Live cabinet backglass

On a generated 3D head the renderer also composites the pack onto the
physical glass. Front and perspective views use the same layer order
and source textures as the side panel. A separate topper occupies the
upper third of the composition. The artwork fits the glass with black
margins. Integrated layouts use the live display texture in the opening
and hide the extra speaker-panel score. Detached layouts keep that
physical display. The overhead camera skips the cabinet pass.

The render target is limited to 768 pixels on the longer edge. It only
updates when a layer, its pixels or an embedded score changes. The flat
renderer draws the glass after its static bake. The player leaves
custom VPX cabinet meshes and their own materials alone.

### Local playback tests

Local files inside a sibling `Music/` folder (MP3, OGG, WAV, M4A) follow
`PlayMusic` and `EndMusic`. Only a natural end on the current track fires
`MusicDone`. Nirvana relies on this callback to select gameplay videos.
The folder limit is 512 tracks, 64 MiB per track and 512 MiB total.

```powershell
$env:VPW_OPM_ZIP = "$HOME/Downloads/One Punch Man Pinball.zip"
$env:VPW_NIRVANA_ZIP = "$HOME/Downloads/NIRVANA-TABLE.zip"
$env:VPW_NIRVANA_PACK = "$HOME/Downloads/NIRVANAPUP.zip"
$env:VPW_NIRVANA_LAYOUT = '1,2,3,4,5'
$env:VPW_BROWSER_CHANNEL = 'chrome'
npm --prefix web test -- ultra-tables.spec --workers=3
```

The browser tests wait for attract mode before inserting credits, sample
live balls and scores during all three turns, and check the final script
state. With the pack supplied, they also check the five layout choices,
switch cameras and verify overlay restoration after pause. During play
they check physical panel updates, score placement against the artwork
and video progression while a ball is live. Each
requested layout runs a complete game. The default is option 2.
Evidence is written to `target/scripted-tables`.

### UltraDMD video

For video testing, generate the original blank VPX fixture with Rust. The
test uses Chrome MediaRecorder and Python's standard zipfile module to create
short local clips with alternating colors. It checks the composited DMD,
pause and resume, cancellation and the two-player scoreboard. The WebM
fixture also loads a PuP option with a mixed-case `Displays.pup` that
overrides an empty root list. The MP4 fixture runs without a pack.

```powershell
cargo test -p vpw-game --test ultra_display -- --include-ignored
$env:VPW_BROWSER_CHANNEL = 'chrome'
$env:VPW_ULTRA_VIDEO = '1'
npm --prefix web test -- ultra-video.spec --workers=1
```
