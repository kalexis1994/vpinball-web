# VPB browser transfers and memory measurements

[Stage 2](vpb-bundle-plan.md) provides a standalone transfer module. The
Content action and library import workflow belong to stage 3. The measurements
below cover the transfer itself, excluding gameplay and table parsing.

## Data flow

- [Rust](../crates/vpw-package/src/bundle_encoder.rs) owns the VPB v1 format,
  checksums, sizes, offsets and compression. The native CLI and the
  [WASM bridge](../crates/vpw-bundle-web/src/lib.rs) use the same encoder.
  The Zstandard encoder uses a 2 MiB window, level 3 in WASM and level 6
  natively. Firmware and preview bytes use stored mode.
- The [transfer worker](../web/src/lib/bundle/transfer.worker.ts) loads a
  separate WASM module on demand. The build excludes the optional transfer
  entry, worker and codec from the initial offline cache. First use requires
  access to those assets. The player build excludes the encoder.
- Pass original IndexedDB Blobs from `readLibraryBlob` and `readRom`.
  The worker reads slices of at most 1 MiB with FileReaderSync. It transfers
  one output buffer, then waits for the destination to acknowledge the write.
  File sinks release consumed ArrayBuffers immediately where transfer is
  supported. Custom streams own their buffers. Older runtimes rely on garbage
  collection.
- `inspectBundle` reads the signature, footer and bounded JSON index.
  `extractEntry` reads only the selected range plus that metadata. The shared
  [decoder](../crates/vpw-package/src/entry_decoder.rs) verifies the frame,
  original length and SHA-256 through EOF. Treat writes as provisional until
  the stream closes. The current game loader can still materialize whole
  entries when parsing a table.
- [Destinations](../web/src/lib/bundle/destination.ts) accept a writable file
  handle or a temporary file in the origin private file system (OPFS).
  Temporary output needs an estimated 101% of input plus 1 KiB per entry,
  1 MiB for the index and 44 bytes of framing. Quota can change during a job.
  The fallback allows in-memory assembly only for budgets up to 16 MiB.
  Otherwise the operation fails before reading payloads.
- Pass an AbortSignal to cancel before commit. Errors terminate the worker
  and abort pending writes. A temporary-file consumer must finish copying
  before returning. OPFS files are removed on completion, cancellation or
  failure. A browser crash can interrupt cleanup. A download may require
  another file's worth of free disk space. The benchmark waits for the
  browser download to finish before releasing the temporary file.

## Desktop results

Windows, headless Chrome 159.0.8154.113, release WASM, one export per case.
The small, TNA-size and Nirvana-size tests pair a synthetic 8 MiB compressible
table with a stored binary fixture. The latter two match local PuP ZIP sizes.
They exercise volume only. Actual PuP layout handling belongs to stage 4.
Primus uses a real VPX and the original `primus_104.zip`.

| Case | Input bytes | VPB and temporary bytes | Export seconds | WASM MiB | Largest output chunk MiB |
| --- | ---: | ---: | ---: | ---: | ---: |
| Small | 12,582,912 | 4,195,819 | 0.17 | 5.69 | 1 |
| TNA-size | 396,533,658 | 388,146,569 | 2.86 | 5.69 | 1 |
| Nirvana-size | 1,779,088,767 | 1,770,701,680 | 14.26 | 5.69 | 1 |
| Primus | 1,465,913,846 | 1,453,352,044 | 19.14 | 7.25 | 1 |

Elapsed time includes worker startup and closing the output file. It excludes
fixture preparation, final download and native verification. Timings vary with
disk load. WASM linear capacity grows monotonically within each one-shot job.

| Case | Samples | Worker JS MiB | Page JS increase MiB | Worker backing MiB | Page backing increase MiB |
| --- | ---: | ---: | ---: | ---: | ---: |
| Small | 6 | 0.44 | 0.06 | 0.10 | <0.01 |
| TNA-size | 93 | 0.82 | 0.76 | 1.10 | 1.02 |
| Nirvana-size | 462 | 1.14 | 1.17 | 1.10 | 1.02 |
| Primus | 576 | 1.15 | 0.92 | 1.10 | 1.02 |

Chrome DevTools Protocol sampled V8 heap and backing storage roughly every
20 ms when available. Page increases are relative to the pre-export baseline.
Numbers are sampled peaks and can miss short allocations. Different columns
peak at different times. They cannot be summed into process RAM. Browser
storage, OS caches, renderer and GPU memory are outside these measurements.
Before explicit ArrayBuffer release the Primus worker reached 52.10 MiB
of sampled backing storage and the page increase reached 29.91 MiB.

The native verifier accepted the downloaded Primus VPB. Both original
SHA-256 values matched, and a separate native extraction compared the VPX
and ROM ZIP byte for byte. The native collection run checked 33 tables and
128 payloads in `target/vpb-stage2.jsonl`.

## Budgets and remaining device check

Desktop regression limits per export are 32 MiB of WASM linear memory,
32 MiB of JS heap per worker or page increase, 96 MiB of sampled buffer
storage per isolate and 2 MiB per output message. These guardrails allow
for different garbage collection schedules. The structural limits are one
outstanding write and a 1 MiB input chunk.

**Samsung S24 Ultra** — Pending. No physical device was available over ADB.
Start with the same limits, record device and browser versions, then repeat
the small and two large synthetic exports, cancellation, cleanup and retry
on the phone. Check free space, download completion and native verification.
Set mobile-specific limits from device measurements. Desktop results and
viewport emulation cannot establish a phone memory budget.

## Reproduce

Install the [build prerequisites](../README.md) including clang and llvm-ar.
Run from the repository root with Chrome installed. The large tests are opt-in.
Set `VPW_PRIMUS_TABLE` and `VPW_PRIMUS_104` to absolute local paths to
include the real case. Playwright deletes its download with the test context.

```sh
./build.sh release
cargo build --locked --release -p vpw-package
cargo test --locked -p vpw-package -p vpw-table
VPW_BROWSER_CHANNEL=chrome npm --prefix web test -- bundle.spec.ts library.spec.ts
VPW_BROWSER_CHANNEL=chrome VPW_BUNDLE_MEMORY=1 npm --prefix web test -- bundle-memory.spec.ts --workers=1
VPW_BASE=/vpinball-web/ npm --prefix web run build
VPW_BASE=/vpinball-web/ VPW_TEST_PREVIEW=1 VPW_BROWSER_CHANNEL=chrome npm --prefix web test
```

The [benchmark](../web/tests/bundle-memory.spec.ts) writes per-case JSON
reports to `target/bundle-memory/`. The [browser regressions](../web/tests/bundle.spec.ts)
also check range boundaries, data corruption, cancellation, retry, insufficient
quota and preservation of a previous destination on failure.
