# coding_adventures_provision_codec

The bytes of device provisioning, as [PRV00](../../../specs/PRV00-device-provisioning.md)
lays them out: fragments and reassembly (5.1), the canonical field encoding
(5.3), the handshake messages (5.4), the sealed envelope and the messages inside
it (5.5), and the error names (12).

`no_std`, no heap, no I/O, no cryptography. Nothing has been run on hardware.

## Where it fits

```text
  provision-session, provision-machine      keys, order, state
  provision-codec                           this crate: bytes <-> values
  serial / BLE / access-point adapters      datagrams
```

## Use

```rust
use coding_adventures_provision_codec::request::{Request, Security, SetCredentials};

let request = Request::SetCredentials(SetCredentials {
    txn: &[7; 16],
    ssid: b"example",
    security: Security::Wpa2Personal,
    passphrase: b"an example one",
    hidden: false,
    required_checks: 0,
});
let mut plaintext = [0u8; 192];
let length = request.encode(&mut plaintext).unwrap();
assert_eq!(length, 192); // always, so the length tells nothing
assert_eq!(Request::decode(&plaintext).unwrap().value, request);
assert_eq!(format!("{request:?}"), "SetCredentials(SetCredentials(..))");
// `plaintext` holds the passphrase: seal it, then wipe it.
```

## Memory and secrets

Decoded values borrow the input. The one thing that owns bytes is the
`Reassembler`: two buffers of 2,048 bytes and a table, wiped when a partial
message is given up, at the next datagram after a finished one, and on drop.

The buffer you decode from, and the buffer you encode `SetCredentials` into,
are yours to wipe. `Debug` of `SetCredentials`, the handshake messages, the
envelope, `Info`, fragments (payload) and the reassembler shows no bytes.

No constant-time claim: checking a passphrase's characters, and a padding, stops
at the first wrong byte. Both happen after the record has been opened.

## Canonical form

One byte string per value, with one freedom PRV00 itself gives: an unknown
optional field (tag `0x80` and up) is skipped. `Decoded::skipped` counts them;
when it is zero, encoding the value again gives the bytes that were read.

## Open questions in PRV00

Where the specification is silent, nothing was made up. These need an answer
before `provision-session` can use every message.

| # | question | what this crate does meanwhile |
|---|---|---|
| 1 | the numbers of the errors (section 12) | error fields are a raw `u16`; `ProvisionError` has names only |
| 2 | the type bytes of `Ok`, `Info`, `Status`, `ScanPage` | the first three are read and written as bodies, without a type byte |
| 3 | how the list in `ScanPage` is encoded, and the tags inside an entry | `ScanPage` is **not implemented** |
| 4 | the values of phase, stage, confidence, network state, scan state; the bits of capability, warnings and required checks | carried raw |
| 5 | "retry after" only with `RateLimited` needs question 1 | accepted with any code |
| 6 | "versions, 2 to 16": bytes or entries; may a list repeat a value | bytes (one to eight entries), since v1 has one version; order and repeats kept |
| 7 | may a fragment be empty; what if `count` changes under one `msg_seq` | empty ones are accepted, an empty message is not; a changed count discards the message |
| 8 | the error for a passphrase or security rule broken | `Malformed`; `TooLarge` only past 2,048 bytes |
| 9 | the stages of `Timeout(stage)` | the join stages of section 9, and `Response` |
| 10 | is every field of `Status` required when there is no error | yes (rule 8) |

## Properties

Each has a deliberate defect that its test must catch. The `PRV` ones are
PRV00's own (section 15).

| | property |
|---|---|
| PRV-P1 | one encoding per value; unordered or repeated tags refused |
| PRV-P2 | no input makes a decoder panic |
| PRV-P3 | unknown critical tags refused, unknown optional skipped |
| PRV-P4 | reassembly gives the sent message in any order, or nothing |
| PRV-P39 | every `SetCredentials` is 192 bytes |
| PC-1 | values outside their bounds are refused |
| PC-2 | nothing longer than a message is read or cut up |
| PC-3 | a partial message expires after 5 s |
| PC-4 | discarded bytes are wiped |
| PC-5 | `Debug` shows no name, passphrase or held byte |

PRV00 publishes no byte vectors; `src/example_tests.rs` holds examples written from
its layouts, which are not an independent check.

## Testing

```sh
cargo test -p coding_adventures_provision_codec
```
