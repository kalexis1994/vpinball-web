# Table edition catalog

Keep one UTF-8 JSON record in `data/tables/<machine>/<edition>.json` per
distinct VPX. Use descriptive lowercase names separated by hyphens.
The directory groups related releases for review. Only the SHA-256 of the
original uncompressed VPX selects a record. Renaming, repacking, changing a
ROM or adding a backglass leaves this identity unchanged. Any edit to the
VPX requires a new review. Never infer a mapping from a similar title, ROM,
file size or machine ID.

## Identify an edition

Build the package verifier before checking bundles. The local helper reads
loose VPX files, VPX entries in ZIP archives and verified VPB or legacy VPW
packages. Directory arguments scan immediate files. Output is JSON Lines
with the name, byte count, digest and matching path, or a null profile.

```sh
cargo build --release --locked -p vpw-package
python tools/identify_tables.py "New Table.zip"
python tools/identify_tables.py --require-known "tables"
```

## Add a record

1. Set `schema` to 1, `sha256` to the lowercase 64-digit digest and `size` to
   the VPX byte count. The player uses size to skip unnecessary hashing.
2. Supply `machine.name` and `edition.label`. Include manufacturer, year,
   players, designers, author and version when verified. Keep optional VPS
   and IPDB identifiers in `references`, using an empty object if unknown.
3. Use `artwork` set to `automatic` and an empty `panels` object until
   the edition's textures have been inspected. For verified surfaces use
   `mapped` and follow the [panel convention](../../docs/vpb-format.md#cabinet-profiles).
   Treat each side separately. Check labels and asymmetric marks from outside.
4. For a local source from the same machine, set `donor` to that edition's
   VPX digest. All texture bindings in this record then refer to the donor.
   Chained donors are invalid. Import the source edition into the local
   library before export. Without it the player offers the house design.
5. Use `firmware` and `notes` for local verification hints. They are excluded
   from the compiled catalog and never change ROM selection. Keep artwork,
   firmware, dumps and local paths out of this directory. Use only artwork
   you have permission to include in a bundle.

The Rust build validates records, rejects duplicate identities and compiles
the catalog into both native and WASM players. Unknown editions retain the
normal generated cabinet. Portable profiles in VPB use their own schema.

## Review local artwork

Run the inventory on loose VPX files before editing a catalog record.
Use a JSON array of paths and a new output directory. Supply extra texture
names as optional arguments when reviewing a table with unusual labels.

```sh
cargo run --locked -p vpw-table --example review_cabinet_art -- paths.json target/art-review
```

Each digest directory contains numbered thumbnails and a `review.json`
with texture dimensions, related mesh names, UV bounds and flasher names.
Inspect the images before accepting a crop. UV bounds cover the whole mesh
and may contain multiple panels, empty margins or unrelated objects.
Keep generated sheets local.

The [VPS database](https://github.com/VirtualPinballSpreadsheet/vps-db/blob/main/db/vpsdb.json)
provides machine references, including IPDB links where available.
Treat revisions and mods independently of these references. The catalog
contains no external image URLs or redistribution grants. Local donor
attribution identifies the supplying edition and its recorded author.
An unverified remote image cannot be selected by a catalog record.

The **Cabinet art** screen in **Export as Bundle** adjusts reviewed prints
for the current loose VPX export. Check orientation in the preview and
use **Done** before saving. DirectB2S and generated faces have no static
print to adjust. Opening a saved VPB uses its own panel transforms.

## Verify changes

```sh
cargo test --locked -p vpw-table --lib launcher
cargo test --locked -p vpw-render --lib cabinet
cargo run --locked --release -p vpw-table --example verify_cabinet_profiles -- paths.json target/panel-review
```

Supply a JSON array of loose VPX paths, including any donor editions, and
a new output directory. The verifier builds and reopens temporary VPBs
with art and VPX only, compares donor prints and saves images by digest.
Verify gameplay separately using the original ROMs and media.

For the Chrome round trip, use `web/tests/bundle-roundtrip.spec.ts` with
`VPW_BUNDLE_CASES` set to the absolute path of a JSON array. Each fixture has
a unique `name`, an `inputs` array of absolute paths, a ROM `set` or null,
`profile` set to true and an optional `donor` VPX path. Set `VPW_TEST_PREVIEW=1`,
`VPW_BUNDLE_PLAY=1` and `VPW_CABINET_SHOTS` to an output directory for an
offline baked preview and a capture of the running game. Build the web
app and release verifier first. Use the same `VPW_BASE` as the web build.
