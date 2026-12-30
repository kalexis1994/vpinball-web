# Lossless table packages

For native VPB packaging and extraction, see [VPB v1](vpb-format.md).
The [implementation plan](vpb-bundle-plan.md) covers the proposed
**Export as Bundle** workflow and cabinet artwork convention.

`vpw-package` provides a Rust reader and a native CLI. A VPW v1 package preserves one
VPX and optional loose assets byte for byte. It never parses or rewrites the
table. File contents and basenames survive extraction. Directory structure,
filesystem permissions and timestamps are outside this format.

## Build and use

Run from the workspace root. On Windows the executable has an `.exe` suffix.

```sh
cargo build --locked --release -p vpw-package
target/release/vpw-package pack "Game.vpx" "Game.vpw" --rom-zip "example_01.zip" --asset "Game.directb2s"
target/release/vpw-package list "Game.vpw"
target/release/vpw-package verify "Game.vpw"
target/release/vpw-package unpack "Game.vpw" "Game-restored"
```

Repeat `--asset FILE` for each companion file. Choose one firmware mode.

- `--rom-zip example_01.zip` embeds the original ZIP unchanged and infers the
  set from its filename. The board reads it in memory and the package can
  play with an empty external library. Saves remain separate.
- `--rom example_01` records an external reference. The table resolves firmware
  through the existing library and script rules.
- Omit both options for script-only tables.

Version 1 identifies the optional ROM by a single case-insensitive match
between the filename and `<rom_set>.zip`. Readers predating embedded firmware
reject ZIP entries. Packages written before this extension remain readable.
The engine accepts declared script alternatives and rejects unrelated sets,
with compatibility exceptions for Theatre of Magic's `tom_13` parent
and the documented SPIKE parents for Primus and Pabst. Board initialization still
validates firmware contents. Only package ROMs you can use and distribute
packages only when you have permission for all their contents.

## Launcher artwork

A VPW may contain two additional companions. `launcher.jpg` is a 960 × 540
JPEG up to 1 MiB. `launcher.json` is a UTF-8 profile up to 64 KiB bound to
the first manifest entry's SHA-256. The reader checks both companion hashes.
The browser caches the photo separately from the original screenshot.
Older tables and unreadable cards use the background preview renderer.

Run the inventory first. Inspect the images and object bindings before
assigning roles. A desktop backdrop can contain a floor, duplicate artwork
or a blank area for the playfield. Confirm credits and machine details
against a [VPS record](https://github.com/VirtualPinballSpreadsheet/vps-db/blob/main/db/vpsdb.json).
Keep source IDs and URLs in the profile. Review reuse permissions separately
before including any external artwork.

```sh
cargo run --locked -p vpw-game --example art_inventory -- Game.vpw
target/release/vpw-package list Game.vpw
```

Create `cards/Game/launcher.json` using the table filename stem. Replace the
example digest with the VPX digest. The machine fields below are required.
Additional fields may describe the edition, ROM, references and textures.

```json
{
  "schema": 1,
  "tableSha256": "<VPX sha256>",
  "machine": {
    "name": "Orbit", "manufacturer": "Example", "year": 1985,
    "players": 4, "designers": []
  },
  "textures": {
    "backglass": {"source": "vpx", "name": "Glass"},
    "cabinetSide": {
      "source": "vpx", "name": "Cabinet",
      "cropPercent": [3, 18, 22, 80], "clockwise": 270
    }
  }
}
```

The offline example crops left, top, width and height in percentages before
applying a clockwise rotation in degrees. Omit unknown roles to use automatic
glass selection and a striped cabinet. A `directb2s` backglass source expects
its extracted BackglassImage as `cards/Game/backglass.png` during authoring.
An optional `preview.localDonor` names a sibling table supplying both glass
and side artwork. Only the finished photo needs those pixels at runtime.
The player never opens a donor path or follows URLs in the profile.
The standardized cabinet represents a machine for browsing. It does not
change simulation, lighting, game cameras or firmware.

```sh
cargo run --locked -p vpw-render --example launcher_preview -- cards Game.vpw
target/release/vpw-package append Game.vpw Reviewed.vpw cards/Game/launcher.json cards/Game/launcher.jpg
target/release/vpw-package verify Reviewed.vpw
```

`append` streams existing compressed frames unchanged into a new file.
It refuses duplicate filenames and ZIP additions. To revise existing cards,
unpack and repack with the revised companions and the original firmware mode.
Verify the result and compare the original entries before replacing any package.

## Direct loading

Import a VPW file in the player just like a VPX. The library stores the
original package. The file picker and ZIP importer pass its bytes to Rust.
The same decoder runs in the native simulator and the WebAssembly player.
The native Zstandard encoder is only needed to create packages.

- `vpw_table::summarize` and `read_for_play` recognize the signature in memory.
  Raw VPX inputs are borrowed. A VPW input needs a temporary buffer for the
  uncompressed table. The browser also holds the incoming package during load.
- `vpw_table::ParsedTable::from_path` reads the manifest, primary frame and optional ROM
  directly from disk. It creates no extracted files.
- `vpw_table::ParsedTable` captures group spaces, gate depths and the physics
  profile in one parse. The decoded byte buffer can be released before scene
  construction. Take `embedded_rom` before `into_scene` to attach the ZIP to
  the running machine. Geometry-only helpers discard it.
- `Package::read_entry` seeks to a companion file by manifest index. Each
  requested entry is checked for size, frame boundaries and SHA-256 before
  returning its bytes. Unused assets stay compressed. Run `verify` to check
  the entire package. The player does not render DirectB2S backglasses.

`pack` requires a new output file. `unpack` requires a new output directory.
Both need a writable existing parent directory. On failure they attempt to
remove only outputs they created. Wait for success before consuming outputs.
`list` checks the header, index checksum, names and sizes and prints JSON.
`verify` and `unpack` also decode every frame and check its length and
uncompressed digest. Checksums detect corruption. They do not authenticate
the publisher or establish that a table script is safe to run.

## Local fixtures

The native F-14 tests share the development server's ignored
`web/debug-assets/packages.json`. This file maps short names to local VPB
paths. Paths may be absolute or relative to the directory containing the file.
Only mapped packages are exposed by alias. No table or firmware belongs in Git.

```json
{
  "f14": "D:/Tables/F-14 Tomcat.vpb",
  "circus": "D:/Tables/Circus.vpb"
}
```

`VPW_F14_TABLE` overrides the F-14 mapping for Rust tests. Use the original
1.0 table fixture for these tests. A configured path that cannot be read
fails the test. With no configuration, the tests also look for `f14.vpb`
or the earlier `f14.vpx` in the debug directory. A loose table still accepts
`VPW_ROMS`. Browser tests can use `VPW_TABLE` plus `VPW_EMBEDDED_SET` instead
of a second file in `VPW_ROM`.

## Binary layout

All integers are unsigned little-endian. The layout in order is

| Bytes | Contents |
| --- | --- |
| 4 | Magic bytes `56 50 57 1a` |
| 4 | Version, currently 1 |
| variable | One independent Zstandard frame per file, in manifest order |
| variable | UTF-8 JSON manifest |
| 4 | Manifest length in bytes |
| 32 | Raw SHA-256 of the exact manifest bytes |

The writer streams one file at a time using Zstandard level 6. Placing the
index at the end allows single-pass compression and quick listing by seeking
to the footer. Frame offsets start at byte 8 and advance by each
`compressed_size`. The last frame must end exactly at the manifest.

The manifest has a nullable `rom_set` (1–64 ASCII letters, digits or
underscores) and a `files` array. Each entry has a UTF-8 `name`, integer
`original_size` and `compressed_size` in bytes, and lowercase hexadecimal
`sha256` of the original data. The first entry is the only VPX and must be
nonempty. Names must be unique after lowercasing. Paths, Windows device
names, control characters, trailing spaces and trailing dots are rejected.

The v1 reader limits names to 255 UTF-8 bytes, the manifest to 1 MiB, the
package to 512 files, and decoded contents to 2 GiB per file and 4 GiB in
total. Each frame has a 16 MiB maximum decoder window and a compressed size
limit of 2 GiB plus 16 MiB. Unknown versions and unknown manifest fields
are rejected.

## Reproduce the compatibility check

```sh
cargo test --locked -p vpw-package
cargo test --locked -p vpw-table --test package
python tools/package_corpus.py /path/to/tables --roms /path/to/roms --workers 5 --embed-rom --report target/embedded.jsonl
python tools/package_corpus.py /path/to/tables --roms /path/to/roms --workers 5 --direct --report target/direct.jsonl
python tools/package_corpus.py /path/to/tables --roms /path/to/roms --workers 5 --report target/round-trip.jsonl
```

Build the release CLI first. Leave `VPW_PINMAME_DLL` unset for the Rust
boards. The runner uses loose VPX files in one directory and includes
same-stem `.directb2s` files. With `--direct` the second input is the VPW
itself. With `--embed-rom` the runner packages each reference session's actual
firmware and plays the VPW with an empty ROM directory. It checks the hash
reported for the embedded set. Use `--output DIRECTORY` to keep packages
after verifying extraction and before running direct sessions. Existing
files are never overwritten. Without these options the runner extracts
and checks the VPX and its companions.
It runs each original and candidate with
the same ROM directory and seeds (default 1 and 3, 240 simulated seconds
per run). Packages and extracted files live in temporary directories under
the report parent. Use a new report path for each batch.

The JSONL report contains the manifest, package size, both autoplay records
and differing fields for each table. Wall-clock and load times are excluded.
In direct mode the outer filename and package digest differ by design.
The runner compares the original VPX hash to the manifest and checks the
ROM hashes in both modes. A ROM session must reach Game Over and have
a firmware hash. Script-only sessions need observed ball motion and remain
`unverified` because they lack a ROM Game Over signal. This headless check
does not compare rendered pixels or exercise an external backglass viewer.
