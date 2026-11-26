# Native PCLZ block benchmark

Windows release build. Each row used four 4 MiB windows spaced across one
local dump, split into independent 1 MiB blocks. These numbers measure the
native codec with raw fallback, excluding file reads, zstd selection and
collection deduplication. Every decoded block was compared byte for byte.
The process-wide peak working set was 10,219,520 bytes (9.75 MiB).

| Sample | Original bytes | Encoded bytes | Ratio | Encode | Decode |
| --- | ---: | ---: | ---: | ---: | ---: |
| PS1 BIN | 16,777,216 | 10,908,649 | 65.02% | 38.5 ms | 6.3 ms |
| PS2 ISO | 16,777,216 | 8,112,433 | 48.35% | 45.2 ms | 8.9 ms |
| PS3 ISO | 16,777,216 | 11,290,949 | 67.30% | 35.5 ms | 3.6 ms |

No sampled block used raw fallback. Use the benchmark example with paths
to local dumps to reproduce the measurements.

    cargo run --release --manifest-path px1-core/Cargo.toml --example native_block_bench -- <dump paths>

## Full-size mixed collection

The release-mode integration test packed one local PS1 BIN/CUE, one PS2
ISO, and one PS3 ISO/CUE. In the PS1 test case, the CUE named a BIN that
had been renamed on disk. The test supplied the BIN explicitly, preserved
the CUE byte for byte, and restored its BIN under the name in the CUE.

| Measure | Result |
| --- | ---: |
| Original data | 8,216,941,791 bytes |
| PCLZ archive | 6,734,099,382 bytes |
| Archive ratio | 81.95% |
| Shared source data | 99,614,720 bytes |
| Compression including verification | 90.61 s |
| Extraction including verification | 17.02 s |

All five restored files matched the inputs byte for byte. The test also
exported an encoded certificate and successfully compared it against
the PCLZ. To repeat, set `PCLZ_TEST_PS1`, `PCLZ_TEST_PS2`, and
`PCLZ_TEST_PS3` to paths for the input dumps. Set `PCLZ_TEST_PS1_BIN`
if manually supplying a renamed BIN, and point `TEMP` and `TMP` to a
writable location with enough space for the archive and restored files.

    cargo test --release --manifest-path src-tauri/Cargo.toml --lib full_size_mixed_collection_round_trip -- --ignored --nocapture

## Windows desktop smoke test

Using the release application and a synthetic CUE/BIN pair, the native
picker opened the CUE, prompted for the renamed BIN, and imported the disc.
The desktop app created and verified a PCLZ, exported an encoded certificate,
opened it, and confirmed it matched the archive. The Extract tab restored
both files. A separate byte comparison confirmed the CUE was unchanged and
the BIN was restored under the filename referenced by the CUE.

The Collection tab walkthrough imported two PS2 images and one PS3 ISO in
one picker action. It discovered a differently named, same-folder PS2 CUE
without a separate selection. The flat list showed two game banners and
three discs, with the matching CUE labeled Structure. Compressing from
the tab produced four original file records and a matching encoded
certificate. All original SHA-256 records were checked independently.

The archive-viewer walkthrough opened an existing two-game PCLZ from
Collection, expanded a BIN/CUE disc, and displayed both recorded SHA-256
values. Verify opened with the selected disc, passed both file hashes,
and Back to draft returned to the original draft name.
