# Collection certificate version 1

The optional `.2rt.pclz` certificate records verification of one complete
PCLZ archive. It is independent of Sudo Manager's 2RT V1 binary format.
Its archive SHA-256 is computed over the entire PCLZ file. A second
SHA-256 identifies the archive's directory. Certificate checks establish
consistency with the selected PCLZ and its recorded originals.

## Readable grammar

Blank lines, spaces, tabs and CRLF/LF are accepted. Indentation is visual
only. Each statement occupies one line. Symbols are recognized longest
first. The exact section and property order below is required. Unknown
fields, extra properties, repeated IDs and invalid record counts are
rejected. Game, disc and file IDs start at 1 and are consecutive within
their owning scope. Shared block references use zero-based indices.
Repeated references are allowed and preserve file order.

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

A file whose source BIN was renamed may have an optional `?~SOURCE >> "name"`
line after its SHA-256. A file may have zero or more lines of the form `&1` following its hash.
The supported platforms are the platform tags in the game records. Disc
types are BIN/CUE, ISO, and ISO/CUE. Numbers are unsigned decimal u64.
Strings are double quoted and support escaped quote, backslash, n, r, t.
Booleans are TRUE/FALSE. NONE is null. A certificate's creation time is UTC
seconds since 1970. The protection marker is NONE or PASSWORD.

## Storage

PLAIN is UTF-8 starting with the readable boundary above. ENCODED starts
with eight bytes `2RTPCLZ\x01`, followed by storage mode byte 1. The binary
payload starts with version byte 1 and a canonical unsigned LEB128 record
count. Each record consists of its LEB128 byte length followed by its
typed tokens. The first token identifies the statement type.

| Tags | Meaning |
| --- | --- |
| A0–AA | Symbols in order ^^, ::, ^, +, paired < and > (A4 and AD), ~, @, >>, &, !, ? |
| AB, AC | String, identifier. Each has a LEB128 UTF-8 byte length followed by bytes |
| B0 | Integer as LEB128 |
| B1, B2, B3 | False, true, null |
| B4 | Raw 32-byte SHA-256 |
| B5 | Numeric platform, one byte 1/2/3 for PS1/PS2/PS3 |

Decoders validate the same statement grammar and values as readable
certificates. Encoding is a storage representation.

## Encrypted storage

Mode byte 2 is followed by encryption version byte 1, a 16-byte random
salt, a 24-byte random nonce, and the ciphertext including its 16-byte tag.
The entire 50-byte prefix is authenticated as associated data. Derive
32 bytes with Argon2id v1.3, 65,536 KiB, three iterations and one lane.
Encrypt the native binary payload using XChaCha20-Poly1305. No password
or derived key is stored. Authentication failures do not distinguish an
incorrect password from a modified certificate. Only the certificate
is protected.

The viewer colors tokens with the palette in the user interface stylesheet.
Quoted content and individual escapes use separate lexer token spans.

| Token | Color |
| --- | --- |
| File boundary | #49CF48 |
| System section | #C95AE8 |
| Game declaration | #79E9AC |
| Child media | #E34B9F |
| Type identifier | #8B7CE8 |
| Metadata | #E45D65 |
| Integrity | #65C8F2 |
| Assignment | #B5D94C |
| Shared reference | #E6E6E6 |
| Required | #F58042 |
| Optional | #F2C14E |
| String | #CE9178 |
| Integer | #B5CEA8 |
| Boolean and null | #569CD6 |
| SHA-256 | #9CDCFE |
| Escape | #D7BA7D |

Readers limit certificates to 64 MiB, records to 4,096 bytes and documents
to 2,000,000 records. The Verify viewer can save plain or encoded copies.
Converting an encrypted certificate requires successful authentication.
The resulting plain or encoded copy has an unprotected payload.
