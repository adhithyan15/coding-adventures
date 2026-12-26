# usb-wire

USB descriptors, SETUP packets and the printer class's device id as
[`command-stream`](../command-stream) schemas. Specs:
[USB00](../../../specs/USB00-usb-host-core.md),
[USB03](../../../specs/USB03-usb-host-fake-and-printer-class.md). Bytes to
values only; it opens no device. USB host crates can build their descriptor
types on it.

Covered: device, device qualifier, configuration and other speed (interface,
endpoint, interface association, unknown class records preserved), string,
BOS, SETUP, `GET_DEVICE_ID`. The API contract and limits are in USB00 and
USB03. Not covered: hub, HID report and SuperSpeed
companion descriptors. BOS is unverified.

## Usage

```rust
use usb_wire::{parse_configuration, SetupPacket};

let request = SetupPacket::get_descriptor(2, 0, 0, 255).to_bytes();
let tree = parse_configuration(&[9, 2, 9, 0, 0, 1, 0, 0x80, 50]).unwrap();
assert_eq!((request[3], tree.len()), (2, 1));
```

Listing: `cargo run -p usb-wire --example decode -- configuration file.bin`.

The fixtures in `tests/schema.rs` describe an imaginary "Acme Label" printer;
none is a captured dump.

## Untrusted input

Read device bytes with `parse_configuration`, `parse_configuration_tolerant`
or `parse_other_speed`. They ignore bytes past `wTotalLength`, refuse fewer,
and accept at most 64 interface descriptors, 256 records and 4096 bytes. The
schema constants in `descriptors` are for listing and encoding; they do not
apply the interface limit.

A parsed `Tree` can hold identifiers of one unit (a BOS container ID), so its
`Debug` shows byte runs by length; `expose()` returns the records.

## Verification

| Property | Where |
|---|---|
| UC-P1 round trip, UC-P2 prefixes, UC-P3 termination, UC-P4 SETUP, UC-P5 limits | `tests/properties.rs` |
| PC-P1 framing, PC-P2 any claimed length | `tests/properties.rs` |
| UC-P6 / PC-P6 serial numbers | `tests/serial.rs` |
| one test per parser attack | `tests/hostile.rs` |

Each property has a mutant in the test that it must reject. UC-P7 and UC-P8
of USB00 belong to the host crate.

## Serial numbers

No `Debug` or `Display` output of this crate contains a serial number.
`parse_string` returns a `DescriptorString`, read only through `expose()`.
Keys are compared as letters and digits only (`\0s n` is `SN`), and a serial
repeated in another field is redacted there too (`serial` module; values of
under four characters are redacted only under their own key). A value holding a serial's
first four characters is redacted too, and after any cut so is the last pair. The string and
device-id records are private because their raw values would print the bytes.
Invariant UC-P6, checked by `tests/serial.rs`.

## Weakness matrix

One row for each class of weakness registry v2
([VER15](../../../specs/VER15-weakness-registry.md),
[VER15a](../../../specs/VER15a-weakness-registry-v2-and-lane-matrices.md)).

| CWE | Class | Status and evidence |
|---|---|---|
| 416 | Use After Free | excluded: `#![forbid(unsafe_code)]`, no FFI; analyzer run in BUILD |
| 787 | Out-of-bounds Write | excluded: `#![forbid(unsafe_code)]`, no FFI; analyzer run in BUILD |
| 125 | Out-of-bounds Read | excluded: `#![forbid(unsafe_code)]`, no FFI; analyzer run in BUILD |
| 415 | Double Free | excluded: `#![forbid(unsafe_code)]`, no FFI; analyzer run in BUILD |
| 476 | NULL Pointer Dereference | excluded: `#![forbid(unsafe_code)]`, no FFI; analyzer run in BUILD |
| 190 | Integer Overflow to Buffer Boundary | discharged (tested): arithmetic lint denied; `wTotalLength` bounded to 9..=4096 and compared with the real length (`total_length_against_actual_length`) |
| 78 | OS Command Injection | excluded: capabilities `[]`, verified by the analyzer in BUILD |
| 89 | SQL Injection | excluded: capabilities `[]`, verified by the analyzer in BUILD |
| 22 | Path Traversal | excluded: capabilities `[]`, verified by the analyzer in BUILD |
| 79 | Cross-Site Scripting (XSS) | excluded: capabilities `[]`, verified by the analyzer in BUILD |
| 94 | Code Injection / Eval | excluded: compiled Rust, no eval; schemas are `const` data, never built from input |
| 116 | Improper Output Encoding | discharged (tested): encode is parsed back and compared (`every_single_byte_edit_is_refused_or_round_trips`) |
| 117 | Log Injection | discharged (tested): control characters in device id text are replaced; serial keys redacted in `Debug`; descriptor strings print their length (`a_canary_serial_never_appears`, `tests/serial.rs`). `DeviceId::pairs`, `get` and `DescriptorString::expose` hand the serial to the caller on purpose |
| 400 | Uncontrolled Resource Consumption | discharged (tested): 4096 bytes, 256 records, 64 interface descriptors, depth 3; id text refused over 65,535 bytes, 1024 bytes and 32 pairs kept, 32 serials; fuzz heap budget |
| 409 | Decompression Bomb | excluded: nothing is decompressed |
| 674 | Uncontrolled Recursion | excluded: no recursion |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded: no regular expressions |
| 407 | Inefficient Algorithmic Complexity | discharged (argued): child-count and uniqueness rules are quadratic over at most 256 records |
| 208 | Observable Timing Discrepancy | excluded: no secret operands |
| 330 | Use of Insufficiently Random Values | excluded: no cryptography, keys or randomness |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded: no cryptography, keys or randomness |
| 326 | Inadequate Encryption Strength | excluded: no cryptography, keys or randomness |
| 362 | Concurrent Execution Race Condition | excluded: no threads, no shared mutable state (parsers need `&mut`; tables are immutable) |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | excluded: capabilities `[]`, verified by the analyzer in BUILD |
| 502 | Deserialization of Untrusted Data | discharged (tested): descriptors become integers and borrowed slices only |
| 1321 | Prototype Pollution | excluded: Rust has no prototype chain |
| 20 | Improper Input Validation | discharged (tested): per-field checks, `tests/hostile.rs`, every truncation, every single-byte edit, fuzz `trees` and `records` |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | discharged (tested): record type chosen by `bDescriptorType` against a const table, and each layout re-checks it (`kind`) |
| 704 | Incorrect Type Conversion or Cast | discharged (tested): `as_conversions` denied; narrowing through `try_from` |

### Parser-specific threats

| Threat | Status: discharged (tested) |
|---|---|
| CWE-129 / 191 / 248 / 617 | same lints as the engine; fuzz under `catch_unwind` |
| CWE-770 | `configuration_total_length` never returns more than 4096 |
| CWE-835 zero-length descriptor | `bLength` 0 and 1 are `BadLength` (`a_zero_length_descriptor_ends_the_walk`, UC-P3) |
| CWE-1284 counts | `bNumInterfaces`, `bNumEndpoints`, `bNumDeviceCaps`; the tolerant schema deliberately drops the first two |
| Parser differential | the strict schema accepts a subset of the tolerant one, same nodes; accepted input re-encodes identically. Gap: the host OS parses descriptors its own way and this is not compared |

### Gaps (open, stated)

- Nothing is proved. VER15 sets `proved` or `bounded(k)` floors; every
  "discharged" above is tested or argued evidence, so a release report would
  compute exemptions for those rows. No assurance report is generated yet.
- Fuzzing is seeded mutation whose only coverage signal is the input length
  modulo 512, not instrumented coverage-guided fuzzing.
- The analyzer reads one package's own sources and skips `tests/` and
  `examples/`; a path dependency is covered only by its own BUILD.
- The Rust standard library and compiler are assumed correct. Allocation
  failure aborts.
