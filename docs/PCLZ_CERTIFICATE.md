# PCLZ Collection Certificate Specification

**Format:** `.2rt.pclz`  
**Specification version:** 1  
**Status:** Beta

## Overview

The PCLZ Collection Certificate is an optional verification document associated with a Universal Collection (`.pclz`) archive.

It records the collection structure, original file information, media relationships, compression codecs, and SHA-256 integrity information.

The certificate supports collections containing unrelated games, multi-disc titles, and multiple supported platforms.

Unlike Sudo Manager's `.2rt` multi-disc manifest, `.2rt.pclz` uses an independent symbolic serialization language and native binary encoding.

## Format comparison

| Extension | Purpose |
|---|---|
| `.2rt` | Multi-disc game manifest |
| `.pclz` | Universal compressed game collection |
| `.2rt.pclz` | Universal collection verification certificate |

The collection certificate does not contain the compressed game data and is not required for ordinary PCLZ extraction.

## Supported platforms

| Platform | Identifier | Binary ID |
|---|---|---|
| PlayStation | PS1 | `0x01` |
| PlayStation 2 | PS2 | `0x02` |
| PlayStation 3 | PS3 | `0x03` |

Supported media types:

- `BIN/CUE`
- `ISO`
- `ISO/CUE`

## Certificate structure

A certificate describes the following hierarchy:

    Collection
    ├── Game
    │   ├── Disc
    │   │   ├── File
    │   │   └── Shared block references
    │   └── Disc
    └── Game

Games belonging to different platforms can coexist within the same collection.

## Symbolic serialization language

PCLZ certificates use a dedicated symbolic serialization language rather than JSON, XML, or YAML.

### Syntax reference

| Symbol | Purpose |
|---|---|
| `^^` | File boundary |
| `::` | System section |
| `^` | Game declaration |
| `+` | Child media or file entry |
| `<>` | Type identifier |
| `~` | Metadata property |
| `@` | Integrity property |
| `>>` | Value assignment |
| `&` | Shared block reference |
| `!` | Required property |
| `?` | Optional property |
| `""` | String literal |

### Readable representation

```text
^^2RT.PCLZ~01

::COLLECTION
!~NAME >> "Example"
!~ARCHIVE >> "Example.pclz"
!~CREATED >> 1700000000
!~COUNT >> 1
!~ORIGINAL >> 0
!~ARCHIVESIZE >> 200
?~LOCK >> NONE
@ID >> <64 hex digits>
@SHA256 >> <64 hex digits>

::MEDIA
^1<PS2> "Example game"
  +1<ISO>
    +1<FILE> "Example.iso"
      ~SIZE >> 0
      @SHA256 >> <64 hex digits>

::VERIFY
@ALGORITHM >> SHA256
@VALID >> TRUE
~CODECS >> 0 1 2

^^~
```

Hash placeholders in this example must be replaced with complete 64-character hexadecimal SHA-256 values.

The values are illustrative and do not represent an existing verified archive.

## Grammar and validation

Version 1 readers must enforce the following rules:

- Each statement occupies one line.
- Blank lines, spaces, tabs, CRLF and LF are accepted.
- Indentation is visual and does not determine record hierarchy.
- Multi-character symbols are recognized before shorter equivalents.
- Section and property ordering is fixed.
- Unknown fields and extra properties are rejected.
- Duplicate identifiers are rejected.
- Invalid record counts are rejected.
- Game, disc and file record IDs begin at 1 and are consecutive within their owning scope.
- Shared block references use zero-based indices.
- Repeated shared block references are permitted and preserve reconstruction order.

An optional source filename can be recorded for renamed source BIN files:

```text
?~SOURCE >> "Original filename.bin"
```

Shared block references use the following representation:

```text
&1
&2
&1
```

A file may contain zero or more shared block references following its hash and optional source metadata.

### Data types

| Type | Representation |
|---|---|
| String | Double-quoted UTF-8 text |
| Integer | Unsigned decimal u64 |
| Boolean | `TRUE` or `FALSE` |
| Null | `NONE` |
| SHA-256 | 64 hexadecimal characters |
| Platform | Supported platform identifier |
| Timestamp | UTC seconds since Unix epoch |

Supported string escape sequences:

| Escape | Meaning |
|---|---|
| `\"` | Quotation mark |
| `\\` | Backslash |
| `\n` | Newline |
| `\r` | Carriage return |
| `\t` | Tab |

## Certificate storage modes

The certificate supports three storage representations.

| Mode | Representation | Password required |
|---|---|---|
| PLAIN | Readable symbolic UTF-8 text | No |
| ENCODED | Native binary serialization | No |
| ENCRYPTED | Authenticated encrypted binary payload | Yes |

All three modes represent the same certificate data.

### PLAIN

Plain certificates begin with the readable file boundary:

```text
^^2RT.PCLZ~01
```

They can be inspected using standard text editors.

### ENCODED

Encoded certificates use the native PCLZ binary serialization format.

The certificate begins with an eight-byte signature:

```text
2RTPCLZ\x01
```

The signature is followed by storage mode byte `0x01`.

The binary payload contains:

- Payload version byte `0x01`.
- Canonical unsigned LEB128 record count.
- Length-prefixed records.
- Typed binary tokens.

Each record begins with its canonical unsigned LEB128 byte length, followed by its token data.

The first token identifies the statement type.

## Binary token specification

### Structural tokens

| Hexadecimal | Token | Purpose |
|---|---|---|
| `A0` | `^^` | File boundary |
| `A1` | `::` | System section |
| `A2` | `^` | Game declaration |
| `A3` | `+` | Child record |
| `A4` | `<` | Type opening |
| `A5` | `~` | Metadata property |
| `A6` | `@` | Integrity property |
| `A7` | `>>` | Assignment |
| `A8` | `&` | Shared reference |
| `A9` | `!` | Required property |
| `AA` | `?` | Optional property |
| `AB` | String | Length-prefixed UTF-8 string |
| `AC` | Identifier | Length-prefixed UTF-8 identifier |
| `AD` | `>` | Type closing |

### Typed values

| Hexadecimal | Type | Encoding |
|---|---|---|
| `B0` | Integer | Unsigned LEB128 |
| `B1` | False | Token only |
| `B2` | True | Token only |
| `B3` | Null | Token only |
| `B4` | SHA-256 | Raw 32-byte hash |
| `B5` | Platform | Single-byte platform ID |

Strings and identifiers use canonical unsigned LEB128 byte lengths followed by their UTF-8 contents.

Binary decoding must enforce the same grammar and validation rules as the readable representation.

Encoding is a storage representation, not an encryption mechanism.

## Password-encrypted certificates

Encrypted certificates use storage mode `0x02`.

The encrypted format contains:

| Field | Size |
|---|---:|
| Certificate signature | 8 bytes |
| Storage mode | 1 byte |
| Encryption version | 1 byte |
| Random salt | 16 bytes |
| Random nonce | 24 bytes |
| Ciphertext | Variable |
| Authentication tag | 16 bytes |

The complete 50-byte header prefix is authenticated as associated data.

### Key derivation

| Parameter | Value |
|---|---|
| Algorithm | Argon2id |
| Version | 1.3 |
| Memory | 65,536 KiB |
| Iterations | 3 |
| Parallelism | 1 lane |
| Derived key length | 32 bytes |

### Encryption

| Parameter | Value |
|---|---|
| Algorithm | XChaCha20-Poly1305 |
| Nonce length | 24 bytes |
| Authentication tag | 16 bytes |

The encrypted payload contains the native binary certificate representation.

Passwords and derived encryption keys are not stored in the certificate.

Authentication failures do not distinguish between an incorrect password and modified ciphertext.

Password protection applies only to the certificate. It does not encrypt the associated PCLZ archive.

## Integrity verification

The certificate records two principal archive-level SHA-256 values:

- `@ID` — SHA-256 identifying the archive directory.
- `@SHA256` — SHA-256 calculated over the complete PCLZ archive.

Individual source files also contain their recorded SHA-256 hashes.

Verification establishes consistency between the certificate, its associated archive, and the recorded original files.

A stored verification status is not a replacement for independently verifying the selected archive.

Certificate verification does not independently establish the authenticity of the original physical media.

## Syntax highlighting

The certificate viewer uses a dedicated syntax palette.

| Token | Color |
|---|---|
| File boundary | `#49CF48` |
| System section | `#C95AE8` |
| Game declaration | `#79E9AC` |
| Child media | `#E34B9F` |
| Type identifier | `#8B7CE8` |
| Metadata | `#E45D65` |
| Integrity | `#65C8F2` |
| Assignment | `#B5D94C` |
| Shared reference | `#E6E6E6` |
| Required property | `#F58042` |
| Optional property | `#F2C14E` |
| String | `#CE9178` |
| Integer | `#B5CEA8` |
| Boolean and null | `#569CD6` |
| SHA-256 | `#9CDCFE` |
| Escape sequence | `#D7BA7D` |

Quoted content and escape sequences are highlighted using separate lexer token spans.

## Reader limits

Version 1 imposes the following limits:

| Resource | Maximum |
|---|---:|
| Certificate size | 64 MiB |
| Individual record size | 4,096 bytes |
| Document record count | 2,000,000 |

Readers must reject malformed, oversized, or unsupported certificate data.

## Certificate conversion

The Verify viewer supports exporting certificates as plain or encoded copies.

Converting an encrypted certificate requires successful password authentication.

Exporting an encrypted certificate to either PLAIN or ENCODED removes password protection from the resulting copy.

## Third-party implementation

Applications implementing `.2rt.pclz` support should:

- Recognize the compound extension before matching `.pclz`.
- Validate the internal file signature.
- Detect the certificate version and storage mode.
- Implement the documented symbolic grammar.
- Validate binary token types and record lengths.
- Preserve game, media and file relationships.
- Validate all shared block references.
- Enforce reader limits.
- Independently calculate archive and source-file hashes when performing verification.
- Require successful authentication before displaying encrypted contents.

The certificate format is independent of Sudo Manager's existing `.2rt` binary specification.

## Current limitations

- Specification version 1 supports PS1, PS2 and PS3.
- The readable grammar requires fixed section and property ordering.
- Native binary encoding does not provide confidentiality.
- Password protection does not extend to the associated PCLZ archive.
- Future specification versions may introduce additional platforms, fields and record types.

## Related documentation

- [PCLZ Benchmark Results](PCLZ_BENCHMARK.md)
- [PSX Disc File Compressor](https://github.com/AC9892/PSX-Disc-File-Compressor)
