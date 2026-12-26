# aes-ccm

AES-CCM (RFC 3610; NIST SP 800-38C) and CCM\* (IEEE 802.15.4) on the
fixed-work AES-128 block of the `aes` crate. `no_std`, no allocation, no
capabilities. Crypto brick C1 of
[RAD00](../../../specs/RAD00-radio-stacks.md) sections 6.3 and 6.4.

```rust
use coding_adventures_aes_ccm::{AesCcm, CcmError, SecurityLevel};

let ccm = AesCcm::new(&[7u8; 16]);
// One nonce per message under one key, ever.
let nonce = [1u8; 13];

// CCM: encrypt in place, with an 8-byte tag over header and payload.
let mut payload = *b"hello";
let tag: [u8; 8] = ccm.seal(&nonce, b"header", &mut payload).unwrap();
assert_ne!(&payload, b"hello");
assert_eq!(
    ccm.open(&nonce, b"HEADER", &mut payload, &tag),
    Err(CcmError::TagMismatch)
);
assert_eq!(ccm.open(&nonce, b"header", &mut payload, &tag), Ok(()));
assert_eq!(&payload, b"hello");

// CCM*: the level says what is encrypted and how long the MIC is.
let level = SecurityLevel::Mic32;
let mut mic = [0u8; 4];
ccm.seal_level(level, &[2; 13], b"header", &mut payload, &mut mic).unwrap();
assert_eq!(&payload, b"hello"); // MIC only: still clear
```

## Interface

| Item | Use |
|---|---|
| `AesCcm::new` | holds the key; wiped on drop |
| `seal::<M>`, `open::<M>` | CCM; nonce 7 to 13 bytes; `M` even, 4 to 16, else no compile |
| `seal_level`, `open_level` | CCM\* levels 1 to 7 with a 13-byte nonce |
| `decrypt_unauthenticated` | level 4 only; verifies nothing; needs the `unauthenticated-decrypt` feature |
| `SecurityLevel::from_bits` | level from the air; check it against local policy |

Nonce construction, counters, replay protection and key selection belong to the
caller (the frame security layer). Streaming is not offered: CCM needs both
lengths before it starts.

## Rules the caller keeps

- Never use a nonce twice under one key.
- **If one key is used at more than one security level, encode the level in the
  nonce**, as the IEEE 802.15.4 nonce does (source address, frame counter,
  security level). CCM\* does not bind the level: with one nonce, a level 2
  frame with header `H` and payload `P` also opens at level 6 with header
  `H||P` and an empty payload (likewise 1 with 5, and 3 with 7), because `B0`,
  the associated data and `S0` are the same. The content cannot be forged, but
  what was a payload is read as a header.
- At most 2^61 block cipher calls per key (SP 800-38C appendix B).
- A MIC shorter than 8 bytes is weak; limit failed attempts (appendix B).

## The `unauthenticated-decrypt` feature

Off by default. It adds `decrypt_unauthenticated(level, nonce, payload)` for
level 4 frames, whose content anyone can change unnoticed. A level with a MIC is
refused with `CcmError::LevelHasMic`. Gating it means a build that reads
unauthenticated data says so in its manifest:

```toml
coding_adventures_aes_ccm = { path = "../aes-ccm", features = ["unauthenticated-decrypt"] }
```

It guards against accidental use and is not a barrier: counter mode is its own
inverse, so `seal_level` at level 4 also turns a ciphertext back into the
plaintext. Cargo also unifies features, so one dependent turning it on turns it
on for the others in the same build.

## Constant-time statement

**Unreviewed.** No external review.

- By construction: no table is indexed by secret data (the block cipher is the
  fixed-work path), tags are compared with `ct-compare`, and nothing is written
  for a refused message. Branches and addresses depend on lengths, the nonce
  length, the tag length, the security level and whether the tag matched, all
  treated as public.
- Measured: nothing in this crate. No timing measurement was taken, and the
  generated code of this crate was not inspected. `aes` and `ct-compare` each
  have their own optimized-IR tests for their own functions, on the host
  toolchain; those say nothing about this crate's code, another compiler,
  another target or the processor.
- Not addressed: power and electromagnetic side channels, faults,
  speculative execution.

## Secrets

The key, the CBC-MAC state, keystream blocks, temporary plaintext and computed
tags are held in wipe-on-drop buffers. Wiping is best effort: moves and
registers can keep copies, and the caller's key array and payload buffer are the
caller's to wipe. `Debug` prints `AesCcm(..)`.

## Properties

Each runs 2,000 random cases, and again with a `cfg(test)`-only defect that it
must catch (`src/property_tests.rs`).

| Id | Property | Defect it catches |
|---|---|---|
| CCM-P1 | `seal` equals a plain transcription of SP 800-38C | data flag always set; tag not encrypted |
| CCM-P2 | associated data and payload are padded separately | padding left out |
| CCM-P3 | length prefix of the associated data, to 2^64 - 1 | short form for long data |
| CCM-P4 | any single-bit flip of nonce, data, ciphertext or tag is refused | only the first byte compared |
| CCM-P5 | a refused `open` changes nothing | decrypts before checking |
| CCM-P6 | nonce and payload length limits are exact | payload length unchecked |
| CCM-P7 | the counter fills all `L` bytes | one-byte counter |
| CCM-P8 | a MIC-only level leaves the payload clear and covers every bit | payload left out of the MIC |
| CCM-P9 | level 4 is never "opened" | `open_level` accepts no MIC |
| CCM-P10 | `Debug` shows nothing secret | prints the key |
| CCM-P11 | unauthenticated decryption takes level 4 only (feature) | any level accepted |

## Evidence

Published vectors (`tests/vectors.rs`): all 24 of RFC 3610, all 4 of SP 800-38C
appendix C, and the three IEEE 802.15.4 annex C.2 frames, the last **second
hand** (copied from another project's tests, not from the standard; see the
file). Seeded black-box fuzzing (`tests/fuzz_targets.rs`, 10,000 cases per
target; a further 4 with associated data around 0xff00, where the length
prefix grows) against a plain CCM\* on the table-based block of `aes`, a
development-only dependency. A gate that the defects cannot reach a real build
(`tests/no_test_hooks.rs`). Tests do not show the absence of timing leaks, and
nothing here is a proof.
