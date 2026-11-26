# PCLZ version 1

PCLZ preserves supported disc input bytes in independent 1 MiB blocks. Every
integer in the container header is an unsigned little-endian u64. Offsets are
absolute and measured from byte zero. Readers reject unknown versions, bounds,
encodings, unsupported record counts, and unexpected trailing data.

| Offset | Size | Value |
| --- | --- | --- |
| 0 | 8 | Magic PCLZ followed by bytes 01 00 00 00 |
| 8 | 8 | Offset of the directory |
| 16 | 8 | Directory byte length, at most 64 MiB |
| 24 | 32 | SHA-256 of the exact directory bytes |
| 56 | variable | Independent compressed or raw blocks, in table order |
| Directory offset | declared length | UTF-8 JSON directory |

The directory contains a collection name, a platform table in PS1/PS2/PS3 order, an ordered
game table, and a shared block table. Games carry a platform identifier (PS1, PS2, PS3), a
title, and ordered disc records. Discs carry their source format (BIN/CUE
or ISO) and ordered original-file records. File records contain a filename,
a byte size, a SHA-256 string, and an ordered array of zero-based block IDs.
Games and discs are addressed by their zero-based array indices. A block
record contains absolute offset, encoded length, raw length, codec ID,
and SHA-256 of the decoded bytes. Codec 0 is raw, 1 is the native block
codec below, and 2 is a zstd frame. Block records are contiguous, with no
unreferenced records or payload gaps. Blocks never refer to other blocks.
All non-final file blocks are exactly 1 MiB. The header and directory are
validated on open, and selected blocks and the reconstructed file hashes
are checked when verifying or extracting.

Identical blocks are confirmed byte for byte before sharing. Extraction
uses numbered game and disc directories so separate releases can retain
identical original filenames. The certificate is optional and separate.

## Native block codec version 1

A native stream starts with byte 01 and contains tokens until the declared
raw length is reached. Each token has one opcode and a canonical unsigned
LEB128 length. Values use seven bits per byte, least-significant group
first, and a high continuation bit. Zero counts, overflow, excess output,
unknown opcodes, and trailing bytes are invalid.

| Opcode | Operand following length | Action |
| --- | --- | --- |
| 00 | length literal bytes | Copy literal data |
| 01 | one byte | Repeat the byte |
| 02 | none | Output zeros |
| 03 | unsigned LEB128 distance | Copy from previously decoded output, allowing overlap |

The encoder tracks the previous position of hashed four-byte sequences,
checks exact matches, and emits a run or backreference when worthwhile.
A block whose encoded form is larger can use raw storage. The archive may
also choose zstd when its result is smaller.

## Compatibility and limits

PX1, PS1Z, PS2Z, PS3Z, and CHD retain their existing implementations.
PCLZ ingests raw inputs supported by those workflows, including PS1 multi-BIN
CUE, recognized PS2/PS3 DVD or Blu-ray ISO, and ISO-backed CUE for PS2 and PS3.
Existing platform-specific archives can be extracted through their
original workflows before importing the raw dumps into a collection.

The first version supports up to 4,096 games, 16,384 discs, 500,000
stored blocks, and a 64 MiB directory. Blocks are fixed at 1 MiB except
at the end of each file. Identical content shifted to another position
inside its block is eligible for native or zstd compression but does
not share a block unless the whole block is identical. Block candidates
and directory records are kept in bounded memory. Confirmation reads
the previously written block from the staging archive.
See the [native codec benchmark](PCLZ_BENCHMARK.md).

### Directory field names

- Directory: `name` (string), `platforms` (array of platform IDs), `games`
  (array of game records), `blocks` (array of block records).
- Game: `title` (string), `platform` (PS1, PS2, or PS3 string), `discs`
  (array of disc records).
- Disc: `format` (BIN/CUE, ISO, or ISO/CUE string), `files` (array of
  files in descriptor-first order if there is a descriptor), and optional
  `serial` (string) and `disc_number` (u32) for an identified disc.
- File: `name` (portable filename), `bytes` (u64), `sha256`
  (64 lowercase hex characters), `blocks` (ordered array of u32 IDs).
  The optional `source_name` records the selected BIN name when the CUE names
  it differently. Extraction uses the CUE filename and leaves CUE bytes intact.
- Block: `offset` (u64), `encoded` and `raw` (u32 byte lengths),
  `codec` (u8), `sha256` (64 lowercase hex characters of decoded bytes).

All numbers are nonnegative JSON integers within the type range. The
certificate format has its own typed binary encoding and symbolic grammar.
