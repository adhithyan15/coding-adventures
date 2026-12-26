# aes-cmac

AES-CMAC (RFC 4493; NIST SP 800-38B with AES-128) and AES-CMAC-PRF-128
(RFC 4615), on the fixed-work AES-128 block of the `aes` crate. `no_std`, no
allocation of its own, no capabilities. Crypto brick C2 of
[RAD00](../../../specs/RAD00-radio-stacks.md) section 6.3.

```rust
use coding_adventures_aes_cmac::{aes_cmac, AesCmac, CmacError};

let key = [7u8; 16];
let tag = aes_cmac(&key, b"hello, world");

// The same message in pieces, then a constant-time check.
let mut mac = AesCmac::new(&key);
mac.update(b"hello, ");
mac.update(b"world");
assert_eq!(mac.verify(&tag), Ok(()));

// A truncated tag: the length is part of the type.
let short: [u8; 8] = tag[..8].try_into().unwrap();
let mut mac = AesCmac::new(&key);
mac.update(b"hello, world!");
assert_eq!(mac.verify_truncated(&short), Err(CmacError::TagMismatch));
```

## Interface

| Item | Use |
|---|---|
| `AesCmac::new`, `update`, `finalize` | streaming tag; 48 bytes of secret state |
| `verify`, `verify_truncated::<N>` | constant-time check; `N` from 8 to 16, else no compile |
| `aes_cmac`, `aes_cmac_verify` | whole message |
| `aes_cmac_prf_128` | PRF with a key of any length |

PBKDF2 over this PRF (used by one mesh commissioning scheme) is not here: no
published vector for it has been checked yet
([#23712](https://github.com/adhithyan15/coding-adventures/issues/23712)).

## Constant-time statement

**Unreviewed.** No external review.

- By construction: no table is indexed by secret data (the block cipher is the
  fixed-work path), subkey doubling uses a mask and not a branch, and tags are
  compared with `ct-compare`. Branches and addresses depend on the message
  *length*, the pieces' lengths, the tag length and, in the PRF, the key
  length, all treated as public.
- Measured: nothing in this crate. No timing measurement was taken, and the
  generated code of this crate was not inspected. `aes` and `ct-compare` each
  have their own optimized-IR tests for their own functions, on the host
  toolchain; those say nothing about this crate's code, another compiler,
  another target or the processor.
- Not addressed: power and electromagnetic side channels, faults,
  speculative execution.

## Secrets

The key, running value, buffered block, subkeys and computed tags are held in
wipe-on-drop buffers. Wiping is best effort: moves and registers can keep
copies, `finalize` returns the tag by value, and the caller's key array is the
caller's to wipe. `Debug` prints `AesCmac(..)`.

## Properties

Each runs 10,000 random cases, and again with a `cfg(test)`-only defect that it
must catch (`src/property_tests.rs`).

| Id | Property | Defect it catches |
|---|---|---|
| CM-P1 | subkey doubling is multiplication by x in GF(2^128) | reduction applied unconditionally |
| CM-P2 | tags equal a plain transcription of RFC 4493, all lengths | empty message treated as a full block |
| CM-P3 | any split into pieces gives the same tag | a new piece overwrites the buffer |
| CM-P4 | padding holds nothing from an earlier block | stale bytes left after the 1 bit |
| CM-P5 | any single-bit flip of tag or message is refused | only the first byte compared |
| CM-P6 | truncation keeps the leading bytes | takes the trailing bytes |
| CM-P7 | the PRF derives only keys that are not 16 bytes | always derives |
| CM-P8 | `Debug` shows nothing secret | prints the key |

## Evidence

Published vectors (`tests/vectors.rs`), seeded black-box fuzzing
(`tests/fuzz_targets.rs`, 20,000 cases per target; a third target, 10,000
cases, compares with a
plain one-shot CMAC on the table-based block of `aes`, a development-only
dependency), and a gate that the defects cannot reach a real build
(`tests/no_test_hooks.rs`). Tests do not show the absence of timing leaks, and
nothing here is a proof.
