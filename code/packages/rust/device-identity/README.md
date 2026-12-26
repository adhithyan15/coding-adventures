# device-identity

What a device says it is, however it was found: address, make, model, command
sets, USB ids, mode and a serial number that cannot be printed by accident.
Nothing a device wrote is formatted, and typed text that may identify one unit
is withheld (DIO06, "fail closed").
Spec: [`DIO06-device-identity.md`](../../../specs/DIO06-device-identity.md).

## Where it sits

The base of the device stack: below buses, links and drivers, none of which
need to know about each other to share it. `no_std + alloc`. The IEEE 1284
`KEY:VALUE;` grammar is parsed by `usb-wire`, the only parser of it here.

## Showing a device's own words

`admit_name(device_id, text)` is the check `apply_device_id` applies to names,
for a caller that holds raw descriptor strings: it returns the text made to
fit, or `None` if it may identify the unit (a serial, its ending or a cut copy,
a value under an unknown key, or serial-shaped text, with or without an ID).

The shape is judged on the letters and digits alone, as one string (6 digits in
a row, or 5 digits in 8 or more), so spaces, punctuation, combining marks,
variation selectors and zero-width characters cannot break a serial into
harmless pieces. Command sets are judged one command at a time. A length header
is recognised whatever its bytes: unless the answer starts with a key we know,
a first byte of 0x20 or more is read both as text and as a header.

## Matching a model, and showing it

The shape rule is eager, and drivers are chosen by model, so the two are kept
apart. `model_matches(candidate)` compares with the model the device ID named,
shown or not (`ModelKey`: no text comes out, `Debug` is redacted).
`shown_model()` is for a person and is absent when the name may identify the
unit. A device ID that names two different models (`MDL:A;MDL:B;` or
`MDL:A;MODEL:B;`) names neither: `model_conflict()` is true, `model_matches`
refuses every candidate and no model is shown. Pairs past the parser's limits
are not read; such an ID is marked `truncated`. Real names it withholds:

| model | letters and digits | why |
|---|---|---|
| `ZD420-203dpi` | `ZD420203dpi` | 6 digits in a row |
| `MF743Cdw II 2.0` | `MF743CdwII20` | 5 digits |
| `LaserJet M404-M405` | `LaserJetM404M405` | 6 digits |

## Usage

```rust
use device_identity::*;

let id = parse_device_id(b"MFG:Acme;MDL:LP-800;SN:TEST0001;").unwrap();
let mut device = DeviceIdentity::new(DeviceAddress::Usb {
    bus_path: BoundedText::cut("1-1.4"),
});
device.apply_device_id(&id);
assert_eq!(device.model.as_ref().unwrap().as_str(), "LP-800");
assert_eq!(format!("{:?}", device.model), "Some(<text>)");
assert_eq!(format!("{:?}", device.serial), "Some(<redacted>)");
```

To recognise the same unit later, inject a keyed MAC (the crate holds no key):

```rust
use device_identity::*;
struct AppMac; // e.g. HMAC-SHA-256 under a secret key
impl KeyedHash for AppMac {
    fn keyed_hash(&self, _message: &[u8]) -> Option<[u8; 32]> {
        None // key unavailable: no fingerprint, so bind to nothing
    }
}
let device = DeviceIdentity::new(DeviceAddress::Ble { id: BoundedText::cut("x") });
assert!(device.fingerprint(&AppMac).is_none());
```

A `GET_DEVICE_ID` response goes, whole, to `parse_device_id_response`; other
text known to be short goes to `parse_truncated_device_id`. **Any cut must be
reported**, including a too-short announced length.

## What remains

Typed text (never formatted output) can still hold a serial number that is
under no serial or unknown key and is short or mostly letters, or (in a command
list) split by commas; a copy from the middle of a serial; or a copy in
lookalike characters other than full-width, mathematical, superscript,
subscript (letters and digits), segmented and enclosed forms. Without an ID, a serial written in
other numerals (CJK `四八二`, for one) or all letters is not recognised. Treat typed text as private.

An identity is a **claim** by the device. Do not authorize anything by it.

## Properties

| ID | Property | Mutant it rejects | Evidence |
|---|---|---|---|
| DV-P1 | a formatted id parses back | splits a value on the second `:` | tested (E3) |
| DV-P2 | any input returns, keeping a bounded amount | keeps every part | tested (E3, E4) |
| DV-P3 | `Debug`/`Display` hold no device text, under any key | prints the fields | tested (E3, E4: `tests/serial.rs`) |
| DV-P4 | `BoundedText` has no control character and at most 128 bytes | counts characters | tested (E3, E4) |
| DV-P5 | typed text holds no serial, keyed anyhow, whole or cut | takes the model as sent | tested (E3) |
| DV-P6 | work and heap follow the caps, not the input | copies everything given | tested (`tests/budget.rs`) |
| DV-P7 | a fingerprint is keyed, per unit, and does not print | ignores the key | tested (`tests/fingerprint.rs`) |

## Fault matrix

No I/O: the crate is a pure function of its input and the injected
`KeyedHash`. Bad input and a failing key are the only failures.

| Bad input | Handling | Recovery |
|---|---|---|
| over 65,535 bytes | `TooLong` | caller reports an unknown device |
| a part that is not `KEY:VALUE` | `Malformed` | the identity keeps what it had |
| too long, too many pairs, cut by the transport, announced length too long or too short | kept part without its last pair, `truncated` set | use what is there |
| text that may identify a unit | withheld (absent or `<redacted>`) | match on USB numbers |
| `KeyedHash` returns `None` | no fingerprint | the next call succeeds once the key works |

## Weakness matrix

One row per class of `weakness-registry-v2.json` (VER15, VER15a), Rust.

* **excluded**: cannot happen by construction, for this crate's own code. The
  analyzer does not analyze dependencies (VER08a G-1); in-repo exclusions are
  not inherited here.
* **tested**: applies; attack-pattern tests, fuzzing and a written argument.
  This is **not** the registry's proof floor: no machine proof exists, so under
  VER15 section 4 each such row is an unapproved exemption, not `discharged`.
* **gap**: applies and is not dealt with here.

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 416 | Use After Free | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 787 | Out-of-bounds Write | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 125 | Out-of-bounds Read | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 415 | Double Free | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 476 | NULL Pointer Dereference | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 190 | Integer Overflow to Buffer Boundary | tested | only bounded lengths are added; `tests/hostile.rs`. No proof |
| 78 | OS Command Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 89 | SQL Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 22 | Path Traversal | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 79 | Cross-Site Scripting (XSS) | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 94 | Code Injection / Eval | excluded | Rust has no eval; no dynamic loading (analyzer) |
| 116 | Improper Output Encoding | tested | control characters are removed or replaced in every stored string; `tests/hostile.rs` |
| 117 | Log Injection | tested | formatting holds no device text (DV-P3); typed text has no control or direction character (DV-P4) but is still untrusted |
| 400 | Uncontrolled Resource Consumption | tested | DIO06's caps; `tests/budget.rs` and the fuzz allocation budget |
| 409 | Decompression Bomb | excluded | nothing is decompressed |
| 674 | Uncontrolled Recursion | tested | no recursion (source review; no call-graph proof) |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded | no regular expressions |
| 407 | Inefficient Algorithmic Complexity | tested | every operation is linear in its input |
| 208 | Observable Timing Discrepancy | excluded | the MAC key stays inside the caller's `KeyedHash`; the crate compares no secret |
| 330 | Use of Insufficiently Random Values | excluded | the crate draws no random numbers |
| 327 | Use of Broken or Risky Cryptographic Algorithm | **gap** | the MAC is the caller's; the crate cannot check that it is one |
| 326 | Inadequate Encryption Strength | **gap** | the key and its length are the caller's |
| 362 | Concurrent Execution Race Condition | excluded | no threads; `&mut` gives one user at a time |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | excluded | no shared external resource is checked and then used |
| 502 | Deserialization of Untrusted Data | tested | hand-written parser of untrusted text in `usb-wire`; 100,000 arbitrary inputs in `tests/fuzz_targets.rs` |
| 1321 | Prototype Pollution | excluded | Rust has no prototype chain |
| 20 | Improper Input Validation | tested | `tests/hostile.rs`, DV-P2 |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | excluded | static types, no `unsafe`, `transmute` or downcasting |
| 704 | Incorrect Type Conversion or Cast | excluded | no `as` casts in `src/` |

Classes outside the registry, asked for as well:

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 129 | Improper validation of array index | excluded | no indexing in `src/` (clippy `indexing_slicing` denied) |
| 248 | Uncaught exception / reachable panic (and 617) | tested | no `unwrap`/`expect`/`panic!` in `src/`; fuzz under `catch_unwind` |
| 252 | Unchecked return value | tested | the parser result is matched; clippy `-D warnings` |
| 345 | Insufficient verification of data authenticity (storage, peer) | **gap** | an identity is whatever the device claims; a swapped or spoofing device is not detected (PRN16 addresses label authenticity, not devices) |
| 835 | Loop with unreachable exit | tested | loops are over finite slices |

CWE-191 and 1284 are covered by rows 190 and 20, CWE-770 by row 400.

## Tests

`tests/properties.rs`, `review.rs`, `fail_closed.rs`, `fingerprint.rs`, `budget.rs`,
`serial.rs`, `hostile.rs`, `broken_up.rs`, `model.rs`, `model_conflict.rs` and `fuzz_targets.rs` (100,000 cases). Measured
2026-12-26 with `cargo llvm-cov --branch`: lines of `src/lib.rs` 100%, branches
99% (132 of 134). No gate enforces it.
