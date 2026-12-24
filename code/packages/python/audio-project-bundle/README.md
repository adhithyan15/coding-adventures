# coding-adventures-audio-project-bundle

Pure Python parity port of `AUD10` (`audio-project-bundle`): deterministic,
zero-capability, zero-regex (`CWE-1333`) in-memory audio project bundle
persistence, canonical JSON manifest serialization, FIPS 180-4 SHA-256
content-addressed clip binding, strict `CWE-22` relative path containment,
checksummed recovery journaling, and CMX 3600 EDL / Audacity Label Track
interchange.

## Features

- **Canonical JSON Project Manifest (`json_canon`, `manifest`)**:
  - Bounded iterative RFC 8259 parser/serializer (`MAX_JSON_DEPTH = 32`,
    `MAX_MANIFEST_BYTES = 16 MiB`, `MAX_ASSETS = 16,384`, zero recursion, zero
    regex).
  - Rejects duplicate keys, trailing garbage, `NaN`/`±Inf`, malformed numbers,
    unknown fields, and symlink/junction bundle metadata.
- **Pure-Python FIPS 180-4 SHA-256 & CRC32C (`checksum`, `manifest`)**:
  - Self-contained `Sha256Hasher`, `sha256_bytes`, `sha256_hex`, and Castagnoli
    `crc32c` binding `asset_id`, `byte_len`, `rel_path`, and `content_sha256`.
- **Strict Relative Path Containment (`path_guard`, `CWE-22`)**:
  - Rejects `..`, `.`, leading/trailing `/`, backslashes & UNC paths, Windows
    drive letters, NTFS Alternate Data Streams (`:`), NUL/control/BIDI chars,
    trailing dots/spaces, and Windows reserved device names (`CON`, `PRN`,
    `AUX`, `NUL`, `CONIN$`, `CONOUT$`, `CLOCK$`, `COM1..9`, `LPT1..9`, and
    superscript `COM¹..³`/`LPT¹..³`).
- **Checksummed Recovery Journal (`journal`)**:
  - Monotonic sequence numbers (`<= MAX_JOURNAL_ENTRIES = 65,536`) with
    SHA-256 + CRC32C entry chaining (`AJR1`) and deterministic prefix recovery.
- **CMX 3600 EDL & Audacity Label Track Interchange (`interchange`)**:
  - Linear-time zero-regex parsers and formatters with strict `CWE-116`
    validation, validated SMPTE timecodes (`24/25/29.97/30/48/50/60` fps),
    incremental line scanning, and finite non-negative non-decreasing labels.
- **Explicit Non-Rollback `WorkBudget` & Warrant Contract (`budget`, `warrant_ops`)**:
  - Hardened `WorkBudget` with cumulative `MAX_WORK_BUDGET` and `MAX_ALLOC_BYTES`
    enforcement and exact-domain Warrant v1 operations (`audio-project-bundle.warrant`).
