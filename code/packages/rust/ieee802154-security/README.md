# ieee802154-security

From-scratch IEEE 802.15.4 security primitives.

This package sits immediately above `ieee802154-core`. The core package parses
frame structure. This package starts turning that structure into the inputs a
security engine needs: CCM* nonces, secured-frame byte accounting, AES-CCM*
encryption/decryption, replay checks, and key lookup.

## Current Scope

- CCM* nonces for both IEEE 802.15.4 and Zigbee
- secured-frame byte material extraction
- AES-128 CCM* encryption/decryption for 13-byte nonces and 32-bit counters
- outgoing frame counters that survive resets
- incoming replay protection bound to authentication
- redacted, self-wiping keys and a small in-memory key store

## Not Yet Implemented

- a real persistent `FrameCounterStore` (callers supply one)
- persistent replay windows (callers may save and `restore` them)
- TSCH nonces, 40-bit counters, and the clear payload prefix of beacons, 2015
  MAC commands and frames with information elements when they are encrypted
- integration with Vault-backed real key custody

## Layer Position

```text
zigbee-security / thread-security
    |
    v
ieee802154-security
    |
    v
ieee802154-core
```

This package is still pure computation. It does not know about radios, files,
Vault, or OS services.

## Secured Frame Parts

`SecuredFrameParts::parse` cuts a received frame into what CCM* needs:

```text
| header | open payload | private payload | MIC |
\__ authenticated_data __/\ encrypted_payload /
```

Without encryption the whole payload is open. An encrypted data frame has no
open part; a pre-2015 MAC command keeps its command identifier open.
`SecuredFrameParts::parse` takes the bytes as received (without FCS) and
authenticates that header verbatim; reserved bits that are set are refused.
`decrypt_and_verify` returns the whole payload, but says nothing about whether
the frame is new: receivers use `IncomingReplayGuard`. It refuses levels `None`
and `Enc`, which have no MIC; `decrypt_unauthenticated` reads those, and its
output must be treated as forgeable.

## Nonces

```text
              source (8)     counter (4)    last byte
802.15.4      big-endian     big-endian     security level
Zigbee        little-endian  little-endian  security control field
```

`NonceLayout` makes the choice explicit. For Zigbee, restore the security level
bits (sent as zero) before building the nonce.

## Keys

`Aes128Key` is neither `Copy` nor `Clone`, prints `Aes128Key(..)`, has no `==`
and is wiped on drop. Wiping is best effort: moves can leave stale bytes, and
the array passed to `new` is the caller's to wipe.

## Outgoing Frame Counters

```rust
use ieee802154_security::{InMemoryFrameCounterStore, OutgoingFrameCounters};
use std::num::NonZeroU32;

// A fake for tests. Real devices implement `FrameCounterStore` over flash.
let mut store = InMemoryFrameCounterStore::new();
let block = NonZeroU32::new(64).unwrap();
let mut counters = OutgoingFrameCounters::new(&mut store, block);
// Once, when fresh keys are installed.
counters.provision(0x0011_2233_4455_6677, 0).unwrap();
assert_eq!(counters.reserve_next(0x0011_2233_4455_6677).unwrap().value(), 0);
```

Blocks are reserved durably before use, so a reset skips the rest of a block.
There is one counter per source address. A missing, unreachable, damaged or
regressed record, or an exhausted counter space, is a typed error. A record
restored from an old backup *while the device is off* cannot be detected: the
store must not be rolled back, or the keys must be replaced.

**Single use of a nonce is not enforced.** `ccm_star_encrypt` accepts any
nonce and does not know about leases, and the `SecurityContext` made from a
lease can be cloned. A sender must take a fresh lease for every frame and
encrypt exactly once with it.

## Replay Protection

`IncomingReplayGuard::open_frame` takes the received bytes, the key and the
receiver's minimum security level. It authenticates, checks the counter against
the window for (source, key identifier), then advances it. A forged frame cannot
move the window. Levels without a MIC, or below the minimum, are refused.

## Testing

`tests/vectors.rs` checks the IEEE 802.15.4 Annex C beacon, data and command
frames and a worked Zigbee network-layer frame; the unit tests also check
RFC 3610 packet vector #1.
