# aes-mmo

The Matyas-Meyer-Oseas hash on AES-128 as Zigbee specifies it, HMAC over it,
and the link key that an install code gives. On the fixed-work AES-128 block of
the `aes` crate. `no_std`, no allocation, no capabilities. Crypto brick C4 of
[RAD00](../../../specs/RAD00-radio-stacks.md) sections 6.3 and 6.5.

```rust
use coding_adventures_aes_mmo::{aes_mmo_hash, keyed_hash, InstallCode};

let digest = aes_mmo_hash(b"message").unwrap();
assert_eq!(digest.len(), 16);

// The keyed hash (HMAC). The result is wiped when dropped.
let tag = keyed_hash(&[7u8; 16], b"message").unwrap();
assert_ne!(*tag, digest);

// An install code with its CRC, as printed on a device. A published example,
// never a code to use.
let code = [
    0x83, 0xfe, 0xd3, 0x40, 0x7a, 0x93, 0x97, 0x23, 0xa5, 0xc6, 0x39, 0xb2,
    0x69, 0x16, 0xd5, 0x05, 0xc3, 0xb5,
];
let link_key = InstallCode::parse(&code).unwrap().link_key();
assert_eq!(link_key[..4], [0x66, 0xb6, 0x90, 0x09]);
```

## Interface

| Item | Use |
|---|---|
| `aes_mmo_hash`, `AesMmo` | the hash, whole or in pieces |
| `keyed_hash`, `keyed_hash_verify` | HMAC over the hash; constant-time check |
| `InstallCode::parse` | 8, 10, 14 or 18 bytes, CRC included; typed error |
| `InstallCode::link_key` | the preconfigured link key |

A message of 2^29 bytes or more is refused (`MmoError::MessageTooLong`).
`keyed_hash` and `keyed_hash_verify` refuse a message above
`MAX_MESSAGE_LEN - 16` bytes, because the 16-byte padded key is hashed in front
of it. Which
keyed-hash inputs give the key-transport, key-load and verify-key values is the
Zigbee security layer's business, not this crate's.

## What it does not give you

- A 128-bit hash: about 2^64 work finds a collision. It is here because Zigbee
  uses it, not for new designs.
- The install-code CRC catches typing errors, nothing else. An install code is
  only as secret as the label it is printed on.

## Constant-time statement

**Unreviewed.** No external review.

- By construction: no table is indexed by secret data (the block cipher is the
  fixed-work path), the CRC uses a mask instead of a branch on its bits, and
  the CRC and keyed hash are compared with `ct-compare`. Branches and addresses
  depend on lengths and on whether a check passed, all treated as public.
- Measured: nothing in this crate. No timing measurement was taken, and the
  generated code of this crate was not inspected. `aes` and `ct-compare` each
  have their own optimized-IR tests for their own functions, on the host
  toolchain; those say nothing about this crate's code, another compiler,
  another target or the processor.
- Not addressed: power and electromagnetic side channels, faults,
  speculative execution.

## Secrets

The hash state, the pending block, the padded HMAC key, keyed hashes, link keys
and install codes are held in wipe-on-drop buffers. Wiping is best effort:
moves and registers can keep copies. The plain digest that `aes_mmo_hash` and
`finalize` return, and every buffer of the caller, are the caller's to wipe.
`Debug` prints `AesMmo(..)` and `InstallCode(..)`.

## Properties

Each runs random cases, and again with a `cfg(test)`-only defect that it must
catch (`src/property_tests.rs`).

| Id | Property | Defect it catches |
|---|---|---|
| MMO-P1 | equals a plain transcription of the construction | no feed-forward |
| MMO-P2 | a full last block gets one more | extra block left out |
| MMO-P3 | the long padding from 8192 bytes | 16-bit length always |
| MMO-P4 | any split gives the same hash | a new piece overwrites |
| MMO-P5 | the length limit is exact | length unchecked |
| MMO-P6 | keyed hash is HMAC, long keys hashed | long key cut off |
| MMO-P7 | any flipped bit of a keyed hash is refused | only the first byte compared |
| MMO-P8 | any flipped bit of an install code is refused | CRC ignored |
| MMO-P9 | only the four lengths are install codes | any length |
| MMO-P10 | the link key covers the CRC | CRC left out |
| MMO-P11 | `Debug` shows nothing secret | prints the secrets |

## Evidence

Published vectors (`tests/vectors.rs`): Zigbee annex C.5.1 to C.5.6 and C.6.1,
C.6.2, and four install codes. All are **second hand** (copied from other open
projects, not read from the specification; see the file). Seeded black-box
fuzzing (`tests/fuzz_targets.rs`, 10,000 cases per target) against a second
implementation on the table-based block of `aes`, and the keyed hash against the
repository's `hmac` crate; both references are development-only and are this
repository's own code. A gate that the defects cannot reach a real build
(`tests/no_test_hooks.rs`). Tests do not show the absence of timing leaks, and
nothing here is a proof.
