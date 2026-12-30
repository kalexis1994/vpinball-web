# Visual Pinball Bundle implementation plan

**Status** — Stages 0 through 6 complete on desktop. Stage 7 covers local
collection migration and offline Chrome validation. Browser batch export
and physical Samsung S24 Ultra validation remain open.

**Goal** — From **Settings → Content**, choose **Export as Bundle** on a table,
save one `.vpb` locally, then import it into an empty library and play offline.
The same cabinet artwork should appear in the library and during play.

## Stage 0 — Baseline and design decisions

- [x] Compare the upstream cabinet model with local tables.
- [x] Check the existing package, artwork and browser storage boundaries.
- [x] Define the proposed panel convention and the first round trip.

### What Visual Pinball standardizes

Reviewed Visual Pinball at `8e216d8c`. Its [example cabinet](https://github.com/vpinball/vpinball/blob/8e216d8cf8aba853c66689124f12ded85a6c2806/src/assets/blankTable.vpz/parts/VRCab.json)
and [backbox](https://github.com/vpinball/vpinball/blob/8e216d8cf8aba853c66689124f12ded85a6c2806/src/assets/blankTable.vpz/parts/VRBackbox.json)
pair individual meshes with named images. Both GLB meshes have their own
`TEXCOORD_0` data. The [primitive renderer](https://github.com/vpinball/vpinball/blob/8e216d8cf8aba853c66689124f12ded85a6c2806/src/parts/primitive.cpp)
uses the object's texture coordinates. We found no required cabinet atlas
layout across tables. A template for one mesh cannot reliably decode another.

Upstream [VPZ](https://github.com/vpinball/vpinball/blob/8e216d8cf8aba853c66689124f12ded85a6c2806/docs/VPZ%20File%20Format.md)
stores editable table data. [VPXZ](https://github.com/vpinball/vpinball/blob/8e216d8cf8aba853c66689124f12ded85a6c2806/docs/Mobile.md)
wraps a table and its companions in a ZIP. Evaluate that folder layout when
designing the manifest. VPB is our own format. Keep existing VPX and
[VPW v1](table-packages.md) input support. Never rename an existing VPW to VPB.

### Evidence from the local library

The 30 VPW packages cover 26 VPS machines. All 30 embedded profiles match
their VPX digest. Of 17 editions with a VPX side texture, 11 rotate it 270°
and six use no rotation. There are nine distinct crop and rotation pairs.
Three more side profiles refer to another local edition and ten have no
side texture. Four backglass profiles also reference a local donor.

The [current profile reader](../crates/vpw-table/src/launcher/artwork.rs)
reads one `cabinetSide`. The [game renderer](../crates/vpw-render/src/cabinet/live.rs)
applies it to both sides and the [preview](../crates/vpw-render/src/preview/cabinet.rs)
shows the right side. A baked thumbnail alone cannot restore a donor texture.

## Cabinet artwork convention

Store one mapping per surface. A source can be reused by several mappings.
The generated preview and live cabinet must use the same Rust resolver.
Preserve authored VR geometry, UVs, script bindings and display surfaces.
Custom VR surface substitution remains a separate, paused task.

| Surface ID | Physical location |
| --- | --- |
| `cabinetLeft`, `cabinetRight` | Body sides, named from the player's position at the flippers |
| `cabinetFront` | Front panel surrounding the coin door and controls |
| `backboxLeft`, `backboxRight` | Outer sides of the head |
| `backglass` | Static glass artwork behind any live display layers |
| `speakerPanel` | Surround for speakers and score displays |

- View every panel directly from outside. Its top-left corner is (0, 0).
  U increases to the viewer's right and V increases downward. Keep lettering
  readable. Mirroring requires an explicit transform.
- Reference a texture in the exact VPX by name or a bundled image by ID.
  Apply a source crop, then clockwise rotation (0, 90, 180 or 270 degrees),
  then optional flips, then fit to the destination. Default to centered
  contain. Define cover and explicit stretch separately.
- Use normalized crop coordinates in the new schema. Record rounding and
  bounds checks in the format specification. Preserve the legacy percentage
  calculation when reading VPW profiles.
- Resolve each side independently. Prefer a user override, then an exact
  edition profile, then a confident local match. When only one side exists,
  allow explicit reuse in readable orientation. Otherwise use the house design.
- Keep the original playfield, coin door, lights, DMD windows and moving
  controls separate from printed art. Avoid baking live pixels into a skin.

Example mapping from the Apollo 13 profile in VPB syntax.

```json
{
  "cabinetRight": {
    "source": { "kind": "vpx", "name": "Cab" },
    "crop": [0.05, 0.19, 0.20, 0.79],
    "clockwise": 270,
    "fit": "stretch"
  }
}
```

## Delivery sequence

Complete and verify each stage before starting the next. Record evidence
under `target/` and keep local tables, firmware and artwork out of Git.

### 1. Specify VPB v1 and prove the Rust round trip

- [x] Write the [binary and manifest specification](vpb-format.md).
  Define a distinct signature and version, a bounded index, relative paths,
  roles, codecs, byte offsets, sizes and SHA-256 for each logical payload.
  Compare ZIP-compatible storage with the existing indexed VPW frames
  before committing to a container.
- [x] Implement the smallest native reader and sequential writer in
  [vpw-package](../crates/vpw-package/src/lib.rs). Support one exact VPX,
  optional firmware ZIP, DirectB2S, launcher profile and preview. Model
  required, optional and missing dependencies explicitly.
- [x] Test stream output without seeking. Reject unsafe paths, duplicate
  case-folded names, overlapping ranges, oversized reads, truncated content,
  unknown required codecs and digest mismatches.
- [x] Use synthetic fixtures in CI. Locally test a script-only table, a
  ROM table and a package with DirectB2S. Compare every original entry
  byte for byte after extraction, including the ZIP. Keep originals untouched.

**Exit** — A fresh process reads each bundle, verifies every entry and
loads the same table and firmware. Existing VPW tests pass. No UI required.

**Local evidence** — The [round-trip verifier](../tools/verify_bundle_roundtrip.py)
checked 30 VPW sources and three loose VPX files. All 128 payloads matched
byte for byte, including 30 firmware ZIPs, four DirectB2S files, 30 profiles,
30 previews and one PDF. The Rust summary reader selected the expected ROM
for all 30 firmware tables and reported three script-only tables. This run
checked selection and integrity. Full games remain a later acceptance check.
The local report is `target/vpb-stage1.jsonl`.

### 2. Bound memory on import and export

- [x] Share Rust format logic between native and WASM. Prototype streaming
  Zstandard and a stored mode for compressed media. Verify encoder support
  on WASM before choosing a dependency. Load export code on demand.
- [x] Read IndexedDB Blobs in slices. Use a dedicated worker, incremental
  hashing and backpressure. Use 1 MiB input chunks and one outstanding write.
  Bound codec windows separately. Read the index and requested ranges on
  import. Avoid whole-bundle copies in JS or WASM.
- [x] Stream to a writable file where supported. Evaluate a quota-checked
  temporary file and download fallback. Handle cancellation, disk limits
  and unsupported large exports before starting. Clean up temporary data.
- [x] Measure peak JS heap, WASM linear memory, in-flight bytes, temporary
  storage, elapsed time and final size. See the [desktop measurements](vpb-browser-memory.md)
  for the small fixture, synthetic TNA and Nirvana sizes and real Primus.
- [ ] Repeat the checks on a physical Samsung S24 Ultra and review its budget.

**Exit** — Additional export memory stays bounded as media size grows.
Publish measurements and a device budget. Confirm cancellation and a
successful retry. Report device results separately from desktop emulation.

### 3. Add Export as Bundle to Content

- [x] Add the per-table action in the [Rust Content screen](../crates/vpw-ui/src/interface/library.rs)
  with keyboard, touch, controller and accessible labels. Keep selection,
  review, progress, cancellation and errors in Rust. Limit browser code to
  file access, worker transport and storage.
- [x] Resolve the exact active firmware, including embedded and compatible
  sets, using the same rules as playback. Show included files, missing
  requirements, size estimate and final filename. Exclude saves, scores,
  settings and caches by default.
- [x] Import VPB into a separate empty browser profile. Keep assets scoped
  to the table. Prevent accidental replacement of another edition or ROM.
  Block a complete export when required media is missing or unsupported.

**Exit** — Export, reimport and complete a local game with the original
library unavailable. Verify a second export preserves the selected assets.
Test dismissing the save dialog and removing a required ROM.

The [browser corpus](../web/tests/bundle-roundtrip.spec.ts) starts from loose
VPX files, ZIPs and optional DirectB2S files. Export accepts VPX and VPB.
It keeps the original bundle in IndexedDB and supplies the player with a
separate firmware range. Re-export verifies the original payloads and uses
any replacement DirectB2S attached to the same edition. Stage 4 extends
the same process to table-local media.

For a local run, build both WASM modules and the release `vpw-package` CLI.
Set `VPW_BUNDLE_CASES` to an absolute JSON file path. Each array entry has
`name`, `inputs` (absolute file paths) and `set` (expected firmware name or
`null`). Set `VPW_BUNDLE_PLAY=1` to verify startup and `VPW_FULL_GAME=1` to
play through Whoa Nellie in development. Run
`npm --prefix web test -- bundle-roundtrip.spec.ts --workers=2`.
With `VPW_TEST_PREVIEW=1` and the same `VPW_BASE` as the production build,
the test goes offline after reimport and reloads before the second export.
Keep the fixtures, ROMs and generated bundles outside version control.

Desktop Chrome validation covered 33 editions with 30 firmware ZIP inputs
and four DirectB2S files. Three tables ran without firmware. The native
verifier checked both downloads, the first index against every input SHA-256
and the second index against the first. Each restored table started in a new
browser context with an empty global ROM store and development assets blocked.
Whoa Nellie completed three balls and reached Game Over with 177 points.
The first Twilight Zone run exposed a numeric `Select Case` in the script.
The corrected detector selected `tz_94h` and the repeat run passed.
In the production build under `/vpinball-web/`, Circus survived an offline
reload, exported a matching second bundle and entered gameplay. The service
worker now caches the default environment map and tolerates differing Origin
headers for same-origin versioned assets.

The [Content tests](../web/tests/content-export.spec.ts) use a simulated file
picker and real browser storage to exercise dismissal, retry and ROM removal.
The corpus uses the browser's download path. Physical devices and the
operating system's native save dialog still require manual testing.

### 4. Include multimedia and external companions

- [x] Add explicit table-to-pack associations. Preserve PuP root, selected
  layout, alternate layouts, folder hierarchy, FlexDMD, UltraDMD, music
  and supported script companions. Keep already compressed files intact
  when recompression provides little benefit.
- [x] Distinguish originals from converted playback files. Older imports
  may only contain a WebM conversion. Report that limitation and offer to
  reattach source media before promising a byte-exact archive.
- [x] Test TNA, Nirvana, One Punch Man and Game of Thrones LE offline.
  Check live scores, video, audio, pause, camera changes and Game Over.

**Exit** — No resource lookup depends on the source machine, another
library entry, a global PuP selection or a network URL.

The [media directory](vpb-format.md#table-media) associates the selected
pack and project files with a single edition. When importing loose tables,
match an unambiguous literal `cGameName` or the ROM set to a pack root.
Import matching archives together to lock in the layout. Inspect the
export review for missing items. Dynamically computed pack names and
arbitrary paths outside supported directories cannot be inferred. Older
imports missing source files must be imported again from the original ZIP.

To reproduce the [offline test](../web/tests/bundle-media.spec.ts), build the
release CLI, both WASM modules and the production site as in stage 3. Use
Chrome with `VPW_BROWSER_CHANNEL=chrome`, `VPW_TEST_PREVIEW=1`,
`VPW_MEDIA_TEST=1` and the same `VPW_BASE` used at build time. Set absolute ZIP
paths in `VPW_TNA_ZIP`, `VPW_TNA_PACK`, `VPW_NIRVANA_ZIP`, `VPW_NIRVANA_PACK`,
`VPW_OPM_ZIP` and `VPW_GOT_ZIP`. Set `VPW_KEEP_EXPORT=1` for the independent
comparison, which needs about 3 GB for the exported files under
`target/media-check/` in addition to Chrome's temporary storage.

```sh
npm --prefix web test -- bundle-media.spec.ts --workers=2
python tools/verify_bundle_media.py
```

The source comparison covers 1,497 files across the four table ZIPs,
excluding macOS metadata, plus both standalone PuP ZIPs. One Punch Man
retains 43 additional WebM conversions. The browser test closes the
original profile, imports only the VPB and goes offline before reloading.
All four tested editions use scripts without external firmware.

Desktop Chrome completed three balls per game, with pause, resume,
camera changes, score updates and non-silent mixed audio. There were
no media decoder errors. Scores vary with browser timing.

| Edition | Observed score | Additional checks |
| --- | ---: | --- |
| TNA | 4,360 | DirectB2S, PuP captions and drain clip |
| Nirvana | 204,950 | Second layout with separate topper, UltraDMD window and music |
| One Punch Man | 2,784,910 | UltraDMD video frames and original clips |
| Game of Thrones LE | 119,770 | FlexDMD score and Game Over label |

### 5. Implement the panel template and portable profiles

- [x] Migrate the 30 reviewed mappings by VPX digest. Keep the old reader
  and test crop and rotation order against the original profiles.
- [x] Use one panel resolver for both renderers. Test asymmetric text,
  two different sides, missing panels and authored VR cabinets.
- [x] Resolve permitted donor art during export and embed only the required
  asset with attribution. If unavailable, show the fallback before saving.
  Never serialize a local path or the donor table as a dependency.

**Exit** — Preview and gameplay agree after a clean import without donor
tables. Compare both sides, front and head against reference captures.

The [edition catalog](../data/tables/README.md) initially covers 46 unique
VPX digests. The 30 existing editions have reviewed mappings. Another 16
use automatic artwork. Native round trips resolved 109 printed surfaces
excluding backglass images. Four editions used local artwork from another
edition, yielding 24 embedded PNGs including glass. Compare donor prints
pixel for pixel with the local originals in the native verification tool.
The Godzilla Pro S2V edition requires an unavailable Spike2Vpx controller.
Its profile check does not establish gameplay compatibility.

### 6. Enrich and review artwork

- [x] Use [VPS](https://github.com/VirtualPinballSpreadsheet/vps-db) and
  IPDB references as optional identification aids. Match exact table hashes
  first. Ask for confirmation when editions are ambiguous.
- [x] Suggest local images from mesh bindings, UV regions and dimensions.
  Let users inspect and correct each panel. Save those choices in the bundle.
- [x] Restrict export to local mappings with provenance. External images
  are excluded. A future external importer needs per-image author, source
  and verified reuse permission before allowing any embedding.

**Exit** — A manually corrected edition reopens identically offline.
Changing its mapping leaves other editions of the same machine untouched.

All 16 previously automatic editions have reviewed records. The 46 native
round trips produced 165 exterior prints, plus the glass or live display.
The [review tool](../data/tables/README.md#review-local-artwork) reports
mesh UV bounds, texture dimensions and flasher bindings. The catalog uses
VPS and IPDB for machine-level references only. A reviewed VPX digest
selects the actual artwork. Some game projects reuse metadata from an
unrelated base table.

The Rust export editor previews mapped VPX and donor prints and supports
quarter turns, flips, fit and per-panel reset. The Primus round trip
changed only the right print and verified identical payload digests on
re-export. Source selection and crop changes remain catalog operations.
Previously saved bundles preserve their own profile. Editing an imported
bundle in place and importing remote artwork remain outside this workflow.

### 7. Validate the collection and consider batch export

- [x] Rehearse migration on copies of all 30 packages. Compare payload
  hashes, firmware selection, cabinet captures, playability and memory.
- [ ] Add batch export only after individual exports pass. Process one
  table at a time with independent results, cancellation and retry.

**Exit** — Each table has an explicit pass, failure or unverified result.
Keep original packages until the restored collection has been checked.

The [native migration tool](vpb-format.md#stage-a-reviewed-collection)
streams one edition at a time and verifies existing outputs on retry.
The workflow uses a separate staging directory. Batch download in the
browser remains a separate decision. The measured memory footprint varies
widely even among editions of the same title.

The first 30 VPBs preserve the 30 VPX digests, 27 selected ROM ZIPs,
three DirectB2S files and one PDF. The native seed 1 simulation reached
Game Over on all 27 firmware games with matching archive digests. Big Shot,
El Dorado and Fireball showed ball travel but have no ROM Game Over signal.
Offline desktop Chrome reproduced all 30 reviewed preview JPEGs byte for byte.
Every launch showed ball travel and flipper movement. All 27 boards reported
the expected running set and a nonzero audio sample rate. The largest final
WASM allocation was 1,789 MiB for Medieval Madness. This is linear memory in
one player instance, excluding browser and GPU allocations. Measurements
from concurrent browser tests are unsuitable for FPS comparisons.

The extended collection includes the original and SPIKE editions of Primus,
The Pabst Can Crusher and Whoa Nellie as separate VPX identities.
All 46 distinct editions imported offline in desktop Chrome. The 34 firmware
editions ran their embedded sets. Seven script editions passed launch checks
and four more completed multimedia games. Godzilla Pro S2V passed preview
validation only. The other 45 preview JPEGs matched their reviewed references.
