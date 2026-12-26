# ieee802154-security

From-scratch IEEE 802.15.4 security primitives.

This package sits immediately above `ieee802154-core`. The core package parses
frame structure. This package starts turning that structure into the inputs a
security engine needs: CCM* nonces, secured-frame byte accounting, AES-CCM*
encryption/decryption, replay checks, and key lookup.

## Current Scope

- CCM* nonces for both IEEE 802.15.4 and Zigbee
- secured-frame byte material extraction
- send paths for 802.15.4 and Zigbee frames that spend one counter lease each
- outgoing frame counters that survive resets
- raw AES-128 CCM* (13-byte nonces, 32-bit counters) under `hazmat`
- incoming replay protection bound to authentication
- redacted, self-wiping keys and a small in-memory key store

## Not Yet Implemented

- a real persistent `FrameCounterStore` (callers supply one; the in-memory
  double behind the `testing` feature repeats counters across instances and
  restarts, so never enable that feature in a product)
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
    |               |
    v               v
ieee802154-core   aes-ccm
```

The CCM* mode itself is not implemented here: it is the `aes-ccm` crate, which
runs on the fixed-work AES block and checks the MIC in constant time. This
crate chooses the nonce and says which bytes are the header and which the
payload.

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

`hazmat::NonceLayout` makes the choice explicit. `seal_zigbee` takes the real
security level and sends those bits as zero; a receiver restores them before
building the nonce.

## Keys

`Aes128Key` is neither `Copy` nor `Clone`, prints `Aes128Key(..)`, has no `==`
and is wiped on drop. Wiping is best effort: moves can leave stale bytes, and
the array passed to `new` is the caller's to wipe.

## Sending

```rust
use ieee802154_core::{Address, FrameType, KeyIdentifier, SecurityLevel};
use ieee802154_security::{
    seal_frame, testing::InMemoryFrameCounterStore, Aes128Key, OutgoingFrameCounters,
    OutgoingHeader,
};
use std::num::NonZeroU32;

// A test double (feature `testing`). Real devices implement
// `FrameCounterStore` over flash.
let mut store = InMemoryFrameCounterStore::new();
let block = NonZeroU32::new(64).unwrap();
let mut counters = OutgoingFrameCounters::new(&mut store, block);
// Once, when fresh keys are installed.
counters.provision(0x0011_2233_4455_6677, 0).unwrap();

let header = OutgoingHeader {
    frame_type: FrameType::Data,
    frame_pending: false,
    ack_request: true,
    pan_id_compression: true,
    sequence_number: 1,
    destination_pan_id: Some(0x1234),
    destination: Some(Address::Short(0x5678)),
    source_pan_id: None,
    key_identifier: KeyIdentifier::KeyIndex(1),
};
let key = Aes128Key::new([0; 16]);
let lease = counters.reserve_next(0x0011_2233_4455_6677).unwrap();
// `lease` is moved here: it cannot be used for a second frame.
let frame = seal_frame(lease, &header, SecurityLevel::EncMic32, b"reading", &key).unwrap();
assert!(frame.len() > 7);
```

**A nonce is used once, by construction.** `seal_frame` and `seal_zigbee` are
the send paths. Each takes a lease by value and writes the source address and
counter into the frame itself. A lease cannot be cloned or made by hand, and
its counter cannot be read. Levels without a MIC are not sent. A header a
receiver could not parse is refused before the counter is used, and the lease
is returned in `SealError::unspent`.

Counters are reserved in the store in blocks before use, so a reset skips the
rest of a block. There is one counter per source address. A missing,
unreachable, damaged or regressed record, or an exhausted counter space, is a
typed error. A record restored from an old backup *while the device is off*
cannot be detected: the store must not be rolled back, or the keys must be
replaced. The same applies to provisioning a second, empty store for a source
whose keys are still in use.

## Hazardous Materials

`hazmat` holds raw CCM* and the nonce constructors. It accepts any nonce, so
reuse is the caller's to prevent: it breaks confidentiality and authenticity.
It is for conformance vectors, analysers and upper layers that manage nonces
themselves. Its decryption refuses levels without a MIC.

## Replay Protection

`IncomingReplayGuard::open_frame` takes the received bytes, the key and the
receiver's minimum security level. It authenticates, checks the counter against
the window for (source, key identifier), then advances it. A forged frame cannot
move the window. Levels without a MIC, or below the minimum, are refused.

## Testing

`tests/vectors.rs` checks the IEEE 802.15.4 Annex C beacon, data and command
frames (as carried by Tock/OpenThread, not checked against the standard's text)
and a worked Zigbee network-layer frame; the unit tests also check RFC 3610
packet vector #1.
