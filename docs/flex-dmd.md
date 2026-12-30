# Scripted FlexDMD displays

Import the original table ZIP through Settings → Content. Keep the VPX and its
sibling project directory together.

```
Tables/Example.vpx
Tables/example.FlexDMD/intro.gif
Tables/example.FlexDMD/fonts/score.fnt
Tables/example.FlexDMD/fonts/score.png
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

The supported subset includes groups, labels, frames, static images,
animated GIFs, and sequences of wait, show, repeat and move actions. The
renderer supports RGB and tinted two-bit and four-bit grayscale. It uses the
table's own bitmap fonts as sized substitutes for missing built-in FlexDMD
faces when available. Exact stock fonts, video codecs beyond GIF, UltraDMD,
external device output and general VPX resource URLs remain outside this
subset. FlexDMD project files currently use the ZIP import path.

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
