# coding_adventures_provision_codec

The bytes of device provisioning, as [PRV00](../../../specs/PRV00-device-provisioning.md)
lays them out: fragments and reassembly (5.1), the canonical field encoding
(5.3), the handshake messages (5.4), the sealed envelope and the messages inside
it (5.5), the errors (12) and every number on the wire (20).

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
use coding_adventures_provision_codec::values::{RequiredCheck, RequiredChecks};

let request = Request::SetCredentials(SetCredentials {
    txn: &[7; 16],
    ssid: b"example",
    security: Security::Wpa2Personal,
    passphrase: b"an example one",
    hidden: false,
    required_checks: RequiredChecks::NONE.with(RequiredCheck::Dns),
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

## Numbers on the wire

All of them are in [PRV00 section 20](../../../specs/PRV00-device-provisioning.md#20-wire-registry),
the wire registry; `values`, `ProvisionError`, `request`, `reply` and `scan`
are that registry as types. A reserved type, value or bit is refused with
`Malformed`, never read as another value or a default. A version or suite
number this crate does not know is carried in its list, and an unknown optional
tag is skipped.

A scan page is built entry by entry into the caller's buffer
(`ScanEntry::encode`), then checked and sent as `ScanEntries`.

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
| PRV-P46 | a reserved type, number or bit is refused, never read as another |
| PC-1 | values outside their bounds are refused |
| PC-2 | nothing longer than a message is read or cut up |
| PC-3 | a partial message expires after 5 s |
| PC-4 | discarded bytes are wiped |
| PC-5 | `Debug` shows no name, passphrase or held byte |
| PC-6 | seconds to wait come with `RateLimited` and only then, 1 to 3600 |
| PC-7 | `Refuse` and `Error` carry only their codes |
| PC-8 | version and suite lists ascend and never hold 0 |
| PC-9 | an empty fragment and a changed count are dropped |
| PC-10 | a broken passphrase rule is `Malformed`, not `TooLarge` |
| PC-11 | `Timeout(Response)` is never sent nor read; every other stage is |
| PC-12 | all seven fields of `Status` are required |
| PC-13 | the fields of `Status` agree with its phase |
| PC-14 | a scan page keeps its bounds, and its entries come out as put in |

PRV00 publishes no byte vectors; `src/example_tests.rs` holds examples written from
its layouts, which are not an independent check.

## Testing

```sh
cargo test -p coding_adventures_provision_codec
```
