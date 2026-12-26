# aes-keywrap

AES key wrap and unwrap (RFC 3394; NIST SP 800-38F, "KW") under a 128-bit
key-encryption key, on the fixed-work AES-128 block of the `aes` crate.
`no_std`, no allocation, no capabilities. Crypto brick C5 of
[RAD00](../../../specs/RAD00-radio-stacks.md) sections 6.3 and 6.6.

```rust
use coding_adventures_aes_keywrap::{AesKw, KeyWrapError};

let kw = AesKw::new(&[7u8; 16]);
let key_data = [1u8; 16];

let mut wrapped = [0u8; 24]; // always 8 bytes longer
kw.wrap(&key_data, &mut wrapped).unwrap();

let mut back = [0u8; 16];
kw.unwrap(&wrapped, &mut back).unwrap();
assert_eq!(back, key_data);

wrapped[23] ^= 1;
assert_eq!(kw.unwrap(&wrapped, &mut back), Err(KeyWrapError::Integrity));
assert_eq!(back, [0u8; 16]); // nothing released
```

## Interface

| Item | Use |
|---|---|
| `AesKw::new` | holds the key-encryption key; wiped on drop |
| `wrap` | 16 bytes or more, a multiple of 8, into a buffer 8 bytes longer |
| `unwrap` | the reverse; unverified plaintext is in the output buffer during the call, and a failed check zeroes all of it, losing its previous contents |
| `KeyWrapError` | input length, output length, integrity |

## What it is not

- Deterministic, with no nonce and no associated data: for keys, not messages.
  Equal key data under one key wraps to equal bytes.
- No padding (RFC 5649): the caller's key data must be whole units.
- No 192 or 256 bit key-encryption key: there is no fixed-work block for them.

## Constant-time statement

**Unreviewed.** No external review.

- By construction: no table is indexed by secret data (both directions of the
  block cipher are the fixed-work path), and the check value is compared with
  `ct-compare`. Branches and addresses depend on lengths, the step number and
  whether the check passed, all treated as public.
- Measured: no timing measurement was taken. The `aes` crate has a test that
  inspects the optimized LLVM IR of its two fixed-work block functions, and
  `ct-compare` one of its own, on the host toolchain. The code of this crate was
  not inspected, and nothing was checked for another target or processor.
- Not addressed: power and electromagnetic side channels, faults,
  speculative execution.

## Secrets

The key, the running check value and the blocks in between are held in
wipe-on-drop buffers. Wiping is best effort: moves and registers can keep
copies. The plaintext and wrapped buffers are the caller's, and the caller's to
wipe. `Debug` prints `AesKw(..)`.

## Properties

Each runs random cases, and again with a `cfg(test)`-only defect that it must
catch (`src/property_tests.rs`).

| Id | Property | Defect it catches |
|---|---|---|
| KW-P1 | wrapping equals a plain transcription of RFC 3394 | one pass instead of six |
| KW-P2 | the step number goes in whole | only its low byte |
| KW-P3 | the whole check value is compared | only the first byte |
| KW-P4 | any flipped bit is refused and releases nothing | plaintext left behind |
| KW-P5 | only whole units are taken | part units accepted |
| KW-P6 | at least two units, at most 2^54 - 1 | one unit accepted |
| KW-P7 | `Debug` shows nothing secret | prints the key |

## Evidence

Published vectors (`tests/vectors.rs`): RFC 3394 section 4.1, and a selection of
the NIST CAVP KW vectors for AES-128, the latter **second hand** (see
`tests/data/cavp.rs`). Seeded black-box fuzzing (`tests/fuzz_targets.rs`,
10,000 cases per target) against a second implementation on the table-based
block of `aes`, a development-only dependency and this repository's own code. A
gate that the defects cannot reach a real build (`tests/no_test_hooks.rs`).
Tests do not show the absence of timing leaks, and nothing here is a proof.
