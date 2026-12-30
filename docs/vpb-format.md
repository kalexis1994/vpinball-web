# Visual Pinball Bundle v1

A VPB preserves one VPX and its selected companions byte for byte. The native
CLI reads the files locally. No library access is needed to restore them.

## Use the native CLI

From the workspace root, choose a new output file and a new extraction directory.
On Windows the executable has an `.exe` suffix.

```sh
cargo build --locked -p vpw-package
target/debug/vpw-package pack Game.vpx Game.vpb --rom-zip example_01.zip --asset Game.directb2s --asset launcher.json --asset launcher.jpg
target/debug/vpw-package list Game.vpb
target/debug/vpw-package verify Game.vpb
target/debug/vpw-package unpack Game.vpb Game-restored
```

Repeat `--asset` for each companion. Supply the exact ZIP with `--rom-zip`.
For a script-only table omit the ROM option. Use `--rom example_01` alone
to record a missing external set. Such a bundle still requires that firmware
to play. Verification checks storage integrity. Script matching happens on
table load and the board validates the firmware at boot.

The CLI selects VPB when packing to a `.vpb` destination. Use `.vpw` for
[legacy packages](table-packages.md). The legacy `append` operation only supports VPW.

## Stage a reviewed collection

For a directory of legacy packages with cataloged editions, run these commands
from the repository root. Keep the input directory intact during validation.

```powershell
cargo build --locked --release -p vpw-package
cargo run --locked -p vpw-table --example migrate_table_bundles -- $originals $staging
```

The converter matches editions by the uncompressed VPX digest. Include any
local donor editions in the same directory. It streams one package at a time,
checks each original entry, preserves filenames, sizes, hashes and firmware
selection, then reopens and verifies the staged VPB. The two derived files
are exceptions. A reviewed schema 2 profile replaces the schema 1
`launcher.json`, and the player bakes the preview offline instead of using
the obsolete `launcher.jpg`. Donor prints travel with the new bundle.

The staging filesystem must support hard links. Completed bundles are never
overwritten. Rerunning the command verifies completed files and retries missing
ones. Interrupting the process can leave a `.partial` file in staging.
Unknown editions or missing donor prints fail independently. For a generic
lossless conversion without profile upgrades, unpack and repack every entry.

After building the web player with the same base URL, validate the staged
files in isolated Chrome contexts. Each test imports one VPB through Content,
reloads offline, captures the preview, checks the running firmware and sends
coin, Start, plunger and flipper inputs. A successful launch requires measured
ball travel. Use the [autoplay runner](../tools/autoplay.md) for Game Over.

```powershell
$env:VPW_MIGRATION_ORIGINALS = (Resolve-Path -LiteralPath $originals).Path
$env:VPW_MIGRATION_BUNDLES = (Resolve-Path -LiteralPath $staging).Path
$env:VPW_CABINET_SHOTS = "$PWD/target/migration/verified"
$env:VPW_TEST_PREVIEW = "1"
$env:VPW_BROWSER_CHANNEL = "chrome"
$env:VPW_BUNDLE_PLAY = "1"
$env:VPW_BASE = "/vpinball-web/"
npm --prefix web run build
npm --prefix web test -- migrated-library.spec.ts --workers=1
```

For a separate list of loose editions, set `VPW_MIGRATION_CASES` to a JSON
file containing an array of objects such as `{"name":"Game","set":"example_01"}`.
The name is the VPB basename without its extension. Use a null set for script
games and `"previewOnly": true` only for an explicitly unsupported controller.
Use `"music": true` to require playback of local music during the launch.
The converter and tests never delete input packages.

## Container choice

| Layout considered | Advantage | Cost |
| --- | --- | --- |
| ZIP with a VPXZ-style layout | Existing tools can browse and extract companion folders | A separate manifest and ZIP directory need consistent names, offsets, roles and integrity checks |
| Indexed frames as in VPW | One authoritative index, bounded independent reads and existing Rust decompression on native and WASM | Requires a VPB reader and explicit versioning |

VPB uses indexed frames. Stored payloads avoid recompressing firmware ZIPs
and launcher JPEGs. The indexed layout permits a single forward write to a
non-seekable sink and direct access to a particular companion. A reader needs
the file length and random access. Renaming a VPW or ZIP does not convert it.

## Byte layout

All lengths and offsets count bytes. Offsets are absolute from the first byte.

| Region in order | Encoding |
| --- | --- |
| Header | Eight bytes, hex `56 50 42 1a 01 00 00 00`. The last four bytes are little-endian version 1 |
| Payloads | Contiguous in index order, starting at offset 8, with no padding |
| Index | UTF-8 JSON, at most 1 MiB |
| Index length | Little-endian unsigned 32-bit integer |
| Index digest | 32 raw SHA-256 bytes over the exact JSON bytes |

Read the final 36 bytes, check the length against the file size and limit,
then verify the digest before deserializing. Unknown versions, fields,
roles, firmware states and codecs are errors. SHA-256 detects corruption.
It provides no proof of authorship.

## Index

The root object contains `firmware` and an ordered `files` array.

| Firmware object | Meaning |
| --- | --- |
| `{"status":"undeclared"}` | No set supplied. The caller must still check the table script |
| `{"status":"embedded","set":"example_01"}` | Exactly one matching ZIP present |
| `{"status":"missing","set":"example_01"}` | External dependency declared, ZIP absent |

A set uses 1–64 ASCII letters, digits or underscores. Compare its name with
the ZIP stem ignoring ASCII case. Keep the original ZIP filename and bytes.

Each file has the following fields.

| Field | Rule |
| --- | --- |
| `path` | One relative UTF-8 basename, 1–255 bytes |
| `role` | Must agree with the filename as described below |
| `codec` | `stored` for exact bytes or `zstd` for one independent Zstandard frame |
| `offset` | Unsigned 64-bit start, equal to the end of the previous payload |
| `stored_size` | Unsigned 64-bit length on disk, at most 2 GiB plus 16 MiB |
| `original_size` | Unsigned 64-bit decoded length, at most 2 GiB |
| `sha256` | 64 lowercase hexadecimal characters over the original bytes |

The first entry is a required, nonempty `table` ending in `.vpx`. Only
`firmware` may use `.zip`. Optional roles are `backglass` for one
`.directb2s`, `profile` for `launcher.json`, `preview` for `launcher.jpg`
`media` for the reserved payloads below and `asset` for other files.
Extension and launcher matches ignore ASCII case. Nested VPB and VPW
files are rejected. The outer index is flat. Folders are represented
inside media payloads. Filesystem timestamps and permissions are optional
metadata of the original archives.

The last payload ends exactly at the index. Stored lengths must match the
original lengths. A Zstandard frame must have a nonzero stored size, a window
of at most 16 MiB and no trailing bytes. Validate the decoded length, digest
and any frame checksum. Limit the bundle to 512 entries and 4 GiB decoded.
Reject duplicate lowercase names, separators, Windows reserved names and
characters, control characters and trailing periods or spaces. Extraction
creates a new directory with exclusively created files and attempts to remove
partial output on failure.

## Cabinet profiles

The optional root file `launcher.json` has role `profile` and a 64 KiB limit.
Its schema version is independent of the container version. The reader
requires `tableSha256` to equal the primary VPX entry's lowercase SHA-256.
Schema 1 remains readable for legacy percentage crops. Schema 2 contains
`machine`, `edition`, `references`, `artwork` and a `panels` object. The
[local catalog](../data/tables/README.md) supplies defaults for exact editions.
Existing profiles travel with their bundle on re-export.

| Surface | Raster size | Placement |
| --- | --- | --- |
| `cabinetLeft`, `cabinetRight` | 768 × 192 | Body sides as named from the player's position |
| `cabinetFront` | 384 × 192 | Front behind controls and coin door |
| `backboxLeft`, `backboxRight` | 224 × 480 | Outer head sides |
| `speakerPanel` | 512 × 100 | Surround behind live display elements |
| `backglass` | Source aspect | Static glass with live display layers handled separately |

Each surface faces the viewer standing outside the machine. Coordinates
start at the top left and increase rightward and downward. Each mapping
references a named VPX texture (`source.kind` of `vpx` with `name`), a
bundled PNG (`asset` with `id`), or the live glass controller (`directb2s`).
The optional `crop` is an array of normalized x, y, width and height values.
The whole rectangle must fit inside the image. Multiply each component
by the corresponding source dimension and round down independently,
allowing 1e-9 pixels for floating point error. Reject zero-area crops.
Apply `clockwise` rotation in quarter turns expressed as 0, 90, 180 or 270
degrees, then `flipX` and `flipY` if selected. The default `fit` is centered
`contain` with padding. Use `cover` for a centered crop or `stretch` to
scale both axes independently. The glass keeps its transformed dimensions.

When art comes from another local edition, the exporter verifies that
edition's digest, rasterizes only the requested panels and includes
`attribution` with the source machine, edition, origin and references.
The profile uses root `panel-*.png` names. The reader accepts up to 16 MiB
per PNG, 32 MiB total and at most 4096 × 4096 pixels per image. Missing
donors produce `fallback` set to `house`. Each unresolved face can use
the generated design independently. No local path or donor VPX is needed
on the receiving device.

## Table media

The optional `media` role uses stored, individually hashed ranges. Readers
predating this role reject bundles containing it. The native CLI verifies
and extracts the outer payloads. The browser additionally validates their
contents and supplies table-local media to the player. The VPX parser sees
a projected index excluding firmware and media, keeping large archives
outside the player WASM heap.

| Reserved name | Contents |
| --- | --- |
| `media.json` | Required when media is present. UTF-8 JSON up to 1 MiB |
| `pinup.pupzip` | One PuP tree including all layouts. Dedicated ZIPs retain their exact bytes. For mixed ZIPs, copy the matching compressed records and rebuild the central directory |
| `display.dmdpack` | Up to 128 MiB of FlexDMD and UltraDMD playback data. Each record has a little-endian u16 UTF-8 path length, u32 data length, path and payload. Paths include the project folder |
| `companions.bin` | Concatenated file bytes in descriptor order. Present only for nonempty file lists |

Example descriptor for a pack with one track and a script library.

```json
{
  "version": 1,
  "pinup": { "root": "example", "layout": "example" },
  "display": false,
  "files": [
    { "kind": "music", "path": "album/track.mp3", "size": 123456 },
    { "kind": "original", "path": "Scripts/local.vbs", "size": 120 }
  ]
}
```

Omit `pinup` when absent. Both PuP paths refer to directories in the ZIP.
The selected layout must exist. Setup utilities inside archives are inert.
The display flag must match the playback payload. Original legacy videos
remain under their project paths alongside any generated WebM playback
copies. Other originals include project support files, artwork from a
single-table ZIP and local VBS libraries. Built-in libraries take precedence.
Music paths are relative to the table's Music directory. The browser allows
up to 512 tracks, 80 MiB per track and 768 MiB of music per edition. These
limits cover the 13 uncompressed WAV tracks in each Primus distribution.
Other external files remain capped at 64 MiB per file. All paths are
relative with forward slashes and unique ignoring case within each group.
Reject traversal, size mismatches and missing originals for converted video.

## Rust entry points

- `pack_bundle` creates a new file. `write_bundle` accepts any `Write` sink
  and reads local source paths. Discard unfinished streams after an error.
- `Package::open` recognizes VPW and VPB by signature and checks the index.
  `bundle_index` exposes VPB metadata. `manifest` exposes the common view.
- `copy_entry`, `verify` and `unpack` stream payloads. Treat output as
  provisional until verification returns success. `read_entry` and the current
  player may allocate the whole requested entry. Use `BundleEncoder` and
  `Package::into_entry` for incremental [browser transfers](vpb-browser-memory.md).

## Reproduce the native checks

```sh
cargo test --locked -p vpw-package -p vpw-table
cargo build --locked -p vpw-package
cargo build --locked -p vpw-table --example dump
python tools/verify_bundle_roundtrip.py tables --rom "Loose Game.vpx" roms/example_01.zip --report target/bundle-check.jsonl
```

Use a fresh report path. Repeat `--rom` for each loose VPX needing firmware.
The [verifier](../tools/verify_bundle_roundtrip.py) takes all entries in each VPW or VPB.
For loose tables it includes the specified ZIP and a same-stem DirectB2S.
It uses temporary directories, runs each CLI operation in a fresh process,
checks filenames, sizes, SHA-256 and every byte, and opens the bundle in the
Rust table summary reader to check the selected firmware. This scope excludes
board boot, gameplay and browser performance.
