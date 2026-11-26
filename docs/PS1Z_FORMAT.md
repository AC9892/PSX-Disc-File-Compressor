# PS1Z version 1

A PS1Z bundles 2 through 128 individual PX1 archives and one Sudo Manager
2RT V1 manifest. All integers are little-endian.

| Offset | Layout |
| --- | --- |
| 0 | Eight magic bytes: 50 53 31 5a 01 00 00 00 (hex) |
| 8 | u64 disc count |
| 16 | u64 embedded 2RT length, at most 8 MiB |
| 24 | One u64 compressed payload length per disc, in manifest record order |
| After the lengths | Complete PX1 payloads, concatenated |
| After the last PX1 | Exact 2RT bytes, through end of file |

The manifest platform is `PlayStation`. Each disc record lists its original
CUE first and its BIN second. Paths are relative and start with `Disc N/`,
where N is the disc record number. File sizes and hashes describe the original
decoded bytes. The 2RT checksum and optional Ed25519 signature follow the
Sudo Manager 2RT V1 specification. A valid signature identifies the signing
key. Compare its public key with an independently trusted copy to establish
the signer.

Verify validates the embedded 2RT, verifies every PX1, and compares the
decoded filenames, lengths, and hashes with the corresponding 2RT record.
Full extraction restores the original bytes into numbered folders and writes
the embedded certificate as `Collection.2rt` beside them. Single-disc
extraction validates and restores the chosen PX1 against its record.

See the [PX1 format specification](PX1_FORMAT.md) for payload structure.
