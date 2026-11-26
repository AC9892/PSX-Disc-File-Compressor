# Release notes

## Universal collections

- Create a `.pclz` archive containing PS1, PS2, and PS3 games. Each game can have one disc or an ordered multi-disc set.
- Browse an existing archive from the Collection tab while keeping your draft. Inspect original filenames, sizes, and SHA-256 hashes, then extract or verify individual games, discs, or files.
- The app looks for matching CUE, ISO, and BIN files in the selected file's folder. Matching structure files are grouped with their disc.
- PCLZ shares identical data blocks across the collection and can store blocks using the native codec, Zstandard, or raw bytes.
- Export an optional `.2rt.pclz` verification certificate as readable text, encoded data, or a password-encrypted file.

## Disc compression and identification

- Package one PS1 multi-disc game as `.ps1z`, or export its ordered disc list and file hashes as a standalone `.2rt` manifest. Both workflows support optional signing.
- Recognized PS2 DVD ISOs default to PS2Z. CHD remains selectable for supported PS2 discs.
- PS1 identification prioritizes exact database hashes and the boot serial read from the disc filesystem. Final Fantasy VIII Disc 4 now resolves to `SLUS-00910` even when the BIN references the other discs. Manual identification remains available.
- PS3 ISO-backed CUE imports use the identified game title when available. Optional local game databases improve offline title lookup.

## Verification

A mixed-platform PCLZ round trip restored all five source files with matching SHA-256 hashes. The archive was 81.95% of the original size for that collection. See the [benchmark details](PCLZ_BENCHMARK.md).
