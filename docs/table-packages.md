# Lossless table packages

`vpw-package` is a native Rust library and CLI. A VPW v1 package preserves one
VPX and optional loose assets byte for byte. It never parses or rewrites the
table. File contents and basenames survive extraction. Directory structure,
filesystem permissions and timestamps are outside this format.

## Build and use

Run from the workspace root. On Windows the executable has an `.exe` suffix.

```sh
cargo build --locked --release -p vpw-package
target/release/vpw-package pack "Game.vpx" "Game.vpw" --rom example_01 --asset "Game.directb2s"
target/release/vpw-package list "Game.vpw"
target/release/vpw-package verify "Game.vpw"
target/release/vpw-package unpack "Game.vpw" "Game-restored"
```

Repeat `--asset FILE` for each companion file. Supply the actual external
ROM set ID without its ZIP extension, or omit `--rom` for script-only tables.
The packer records the supplied ID without looking up firmware. ZIP and VPW
files are excluded from loose assets. The player still opens the extracted
VPX through its usual loader and resolves ROMs from the existing ROM library.

`pack` requires a new output file. `unpack` requires a new output directory.
Both need a writable existing parent directory. On failure they attempt to
remove only outputs they created. Wait for success before consuming outputs.
`list` checks the header, index checksum, names and sizes and prints JSON.
`verify` and `unpack` also decode every frame and check its length and
uncompressed digest. Checksums detect corruption. They do not authenticate
the publisher or establish that a table script is safe to run.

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
python tools/package_corpus.py /path/to/tables --roms /path/to/roms --workers 5 --report target/round-trip.jsonl
```

Build the release CLI first. Leave `VPW_PINMAME_DLL` unset for the Rust
boards. The runner uses loose VPX files in one directory and includes
same-stem `.directb2s` files. It runs each original and restored VPX with
the same ROM directory and seeds (default 1 and 3, 240 simulated seconds
per run). Packages and extracted files live in temporary directories under
the report parent. Use a new report path for each batch.

The JSONL report contains the manifest, package size, both autoplay records
and differing fields for each table. Only wall-clock and load times are
excluded from the comparison. A ROM session must reach Game Over and have
a firmware hash. Script-only sessions need observed ball motion and remain
`unverified` because they lack a ROM Game Over signal. This headless check
does not compare rendered pixels or exercise an external backglass viewer.
