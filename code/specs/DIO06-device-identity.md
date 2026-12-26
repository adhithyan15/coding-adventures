# DIO06 — `device-identity`: what a device says it is

| Field | Value |
|---|---|
| Crate | `device-identity` |
| Layer | base of the stack: plain data and one parser, below the bus, link and driver layers |
| Parent | [PRN00](PRN00-composable-print-stack.md) |
| Status | Build, wave A (milestone 1) |
| `no_std` | `no_std + alloc`, `#![forbid(unsafe_code)]` |

## Purpose

One description of a device, however it was found. A USB device, a network
printer and a configured serial port all produce a `DeviceIdentity`, so a
transport adapter does not depend on the printer model, and the printer model
does not depend on any transport.

The IEEE 1284 device-ID string is parsed here because it is not specific to one
transport: the USB printer class returns it from `GET_DEVICE_ID`, IPP returns it
as `printer-device-id`, and network discovery records carry its fields. Each
transport removes its own framing and passes the `KEY:VALUE;` text.

The crate is not printer specific.

## Dependencies and capabilities

`usb-wire` (for the `KEY:VALUE;` grammar). Dev: `test-bootstrap`.
`required_capabilities.json`: `"capabilities": []`.

**Decision (2026-12-23):** `usb-wire` is the only parser of the IEEE 1284
grammar (`parse_device_id_text`, unframed; `parse_device_id_response`, with the
USB length). This crate does not parse text itself; it maps pairs to fields and
redacts serial numbers. The grammar is used by non-USB transports too; if that
dependency on a USB crate becomes a burden, the function moves, not forks.

## API

```rust
/// UTF-8, at most 128 bytes; no control or invisible direction characters.
/// `Debug` writes "<text>" and there is no `Display`: `as_str()` reads it.
pub struct BoundedText(/* private */);
pub enum DeviceAddress {                 // opaque to drivers
    Usb { bus_path: BoundedText }, Net { host: BoundedText, port: u16 },
    Ble { id: BoundedText }, Serial { port: BoundedText },
}
pub enum DeviceMode { Printer, MassStorage, FirmwareUpdate, Unknown }
pub struct UsbIds { pub vendor: u16, pub product: u16 }
/// Holds a serial number that cannot be printed: `Debug` and `Display` write
/// "<redacted>". Built with `Redacted::new(BoundedText)`; `expose()` is the
/// only accessor.
pub struct Redacted(/* BoundedText */);
pub struct DeviceIdentity {
    pub address: DeviceAddress,
    pub make: Option<BoundedText>,
    pub model: Option<BoundedText>,       // for showing only
    pub model_key: Option<ModelKey>,      // for matching only
    pub command_sets: Vec<BoundedText>,   // at most 32: 1284 CMD:, IPP formats, DNS-SD pdl
    pub usb: Option<UsbIds>,
    pub serial: Option<Redacted>,
    pub uuid: Option<[u8; 16]>,
    pub mode: DeviceMode,
}

/// Compare-only: `matches(candidate)`, `is_conflicting()`; no accessor,
/// `Debug` redacted.
pub struct ModelKey(/* BoundedText */);

pub struct DeviceId1284 { pub manufacturer: Option<String>, pub model: Option<String>,
    pub model_key: Option<ModelKey>,
    pub command_sets: Vec<String>, pub fields: Vec<(String, String)>,
    pub serial: Option<Redacted>,
    pub truncated: bool,                // the text was cut, or a limit dropped part
    /* private: what the whole ID showed must not be kept */ }
/// Parses `KEY:VALUE;` text, without framing, that is known to be all of it.
pub fn parse_device_id(text: &[u8]) -> Result<DeviceId1284, IdError>;
/// The same for text the transport knows was cut.
pub fn parse_truncated_device_id(text: &[u8]) -> Result<DeviceId1284, IdError>;
/// A `GET_DEVICE_ID` response: 2-byte big-endian length, then the text.
pub fn parse_device_id_response(response: &[u8]) -> Result<DeviceId1284, IdError>;
pub enum IdError { TooLong, Malformed }

pub trait KeyedHash { fn keyed_hash(&self, message: &[u8]) -> Option<[u8; 32]>; }
pub struct DeviceFingerprint(/* [u8; 32] */);   // bytes(); Debug writes "<redacted>"
impl DeviceIdentity {
    pub fn model_matches(&self, candidate: &str) -> bool;
    pub fn model_conflict(&self) -> bool;       // also on DeviceId1284
    pub fn shown_model(&self) -> Option<&str>;
    pub fn fingerprint(&self, key: &dyn KeyedHash) -> Option<DeviceFingerprint>;
}
```

## Parsing rules

Input is at most 65,535 bytes (`TooLong`). The rest is `usb-wire`'s: only the
first 1,024 bytes and 32 pairs are kept (`truncated` set beyond that); keys
compare case-insensitively (`MFG`/`MANUFACTURER`, `MDL`/`MODEL`,
`CMD`/`COMMAND SET`, the first such key wins,
except that disagreeing model values name no model, below); non-UTF-8 bytes and control
characters become U+FFFD; empty segments are skipped; a segment without `:` or
with an empty key is `Malformed` (ignored if the text is truncated). Padding
(spaces, NULs, other controls, a BOM) is removed from both ends of keys and
values. `IdError` holds no input bytes.

**Any cut must be reported**, including an announced length that is shorter
than what arrived. A transport with a length-framed response gives all of it to
`parse_device_id_response`: a length that promises more, or less (NUL padding
apart), than arrived marks the result truncated (also when it ends inside a
key), and serial numbers and unknown
values are looked for in everything received. Other text known to be short goes
to `parse_truncated_device_id`. Slicing by the announced length and calling
`parse_device_id` is wrong: half a serial then passes for a whole one. Setting
`truncated` afterwards withholds nothing.

When the text is truncated for any reason, the last pair kept is withheld: it
may be half a name, or half a serial number that matches nothing. So no serial
(and no fingerprint from one) comes from a cut pair. If that pair is under a
serial or unknown key, its value counts from one character, and if none of it
arrived, all typed text is withheld.

## Serial numbers: fail closed

A serial number names one unit. A device may send it under any key or inside
its product name, so redaction must not rely on the key.

**Formatting** (`Debug`, `Display`, errors) holds no device-supplied text:
only counts, presence, USB vendor and product numbers, the port and the mode.

**Canonical form** is letters and digits only, upper case, with full-width,
mathematical, superscript and subscript (letters and digits, and the ordinal
signs), segmented and enclosed (circled,
parenthesized, squared, dingbat) letters and digits made plain first (an
enclosed two-digit number stays one numeric character). `plain_form(text)`
gives a caller the same folding. Punctuation is never made plain: pairs are separated
only by the ASCII `:` and `;` of the text as sent. A serial key is one
whose canonical form contains `SERIAL` or is `SN`, `SER`, `SERN`, `SERNUM`,
`SERNO`, `CSN` or `USN`. The first non-empty value under one goes into `serial`
(cut to `BoundedText`'s limit).

**Typed text** (`manufacturer`, `model`, command sets, field keys and values,
and an identity's make, model and command sets) is withheld when it:

1. holds a serial of at least four canonical characters, or the first four
   characters of one (a shortened copy) or the last four (as labels often do);
2. holds a value sent under a key that is none of: a serial key, a name key
   (`MFG`, `MANUFACTURER`, `MDL`, `MODEL`, `CMD`, `COMMAND SET`, `CLS`,
   `CLASS`) or a description key (`DES`, `DESCRIPTION`, `CID`,
   `COMPATIBLEID`), in case it is a serial spelled another way;
3. is shaped like a serial: its letters and digits, taken as one string with
   everything else skipped (spaces, punctuation, combining marks, variation
   selectors, zero-width characters), have 6 digits in a row, or 5 digits in 8
   or more characters. Only an ASCII letter ends a run of digits. A command
   list is judged one comma-separated command at a time;
4. is in the last pair of a truncated text.

`fields` keeps values of name keys only; all others read `<redacted>`. A value
that is withheld makes its field absent; a later duplicate key does not stand
in for it. More than 32 serials, serial endings or unknown values withholds
everything. `apply_device_id` checks text the identity already held, and the
new text, against the identity's serial and everything the parsed ID showed
(rules 1 to 3, every serial key and unknown value, not only the first serial).
Unknown values are not remembered between one ID and the next.

This is deliberately eager: a product name shaped like a serial is not shown.
Real examples: `ZD420-203dpi`, `MF743Cdw II 2.0`, `LaserJet M404-M405`.

**Matching is not showing.** A driver is chosen with `model_matches(candidate)`,
which compares (ignoring ASCII case and outer spaces) with the `ModelKey` made
from the ID's model pair, shown or not; a cut pair makes none. A `ModelKey` has
no accessor and prints `<redacted>`. `model` / `shown_model()` is for a person.

**Disagreeing models.** Every `MDL` and `MODEL` pair is read. An empty value
names nothing: the model is taken from the first non-empty one. If two non-empty
values differ (ignoring ASCII case and outer spaces), the ID names no model:
`model` is absent, the key is conflicting (`is_conflicting()`, matching nothing)
and `model_conflict()` is true on the ID and, after `apply_device_id`, on the
identity, until a later ID names one model. The pair a cut ran through
disagrees only if a whole value does not begin with it. Pairs past the parser's
limits are not read (`truncated` is set).

**What remains** (without an ID this includes serials in other numerals, such
as CJK, and all-letter serials): a serial under no serial
or unknown key and not shaped as in rule 3 (short, mostly letters, or split by
the commas of a command list), a copy from the middle of a serial, and a copy in
lookalike characters that are not made plain (other scripts' letters or digits,
compatibility forms outside the list above) can stay in typed text. It is never formatted; a caller that stores or sends typed text
must treat it as private.

## Names from raw descriptor strings

```rust
pub fn admit_name(device_id: Option<&[u8]>, text: &str) -> Option<BoundedText>;
```

For a caller that holds a device's own strings and its raw `GET_DEVICE_ID`
answer. It withholds what `apply_device_id` withholds, plus serial-shaped words
when there is no ID. The answer need not parse. A leading byte below `0x20` is
a length header. Any other answer that does not start with a name, description
or serial key is read both as text and as a header (8192 bytes or more
announced). A last pair that no `;` closes is possibly cut, and so is the last
pair when the header's length does not match what arrived.
"Invisible direction characters" includes U+034F, U+206A to U+206F and U+3164.

## Fingerprint

For `device-link`'s binding (DIO00). The application injects a keyed MAC (for
example HMAC-SHA-256 with a secret key of at least 128 bits); the crate holds no
key and draws no randomness. An unkeyed or publicly salted hash is not enough:
serial numbers can be enumerated.

The message is a domain tag, a kind, the USB vendor (serial only; the product
number changes with the device's mode) and one identifier: the serial, else a
non-zero UUID, else a BLE id. `None` when none is usable; a serial is not
usable if it is over 124 bytes (it may have been cut), holds U+FFFD, or has
fewer than two different letters or digits. A host name or port path names a
place, not a unit. The same unit found through sources that learn different
identifiers gets different fingerprints.

## Budget

Every loop is over a capped amount, so work does not depend on what a device or
caller put in: parsing refuses over 65,535 bytes; `cut` reads at most 4,096;
`apply_device_id` reads at most 32 command sets and cuts each; formatting reads
no text. The step budget (1,000,000 per 4 KiB case) follows from these caps: it
is not counted at run time. Heap use is measured by the tests.

## Fake

None needed: pure data. Tests build identities and ID strings directly, and
inject a fake `KeyedHash` that can fail.

## Properties

| ID | Property | Mutant it kills |
|---|---|---|
| DV-P1 | `parse_device_id(format(id)) == id` for every valid id | splits a value on the second `:` |
| DV-P2 | any input returns, keeping a bounded amount | keeps every part |
| DV-P3 | no formatted output holds a serial, under any key | derives `Debug` over the fields |
| DV-P4 | `BoundedText` never holds a control character or more than 128 bytes | counts characters instead of bytes |
| DV-P5 | typed text does not hold a serial, keyed anyhow, whole or cut | takes the model as sent |
| DV-P6 | work and heap are bounded by the caps, not the input | copies or reads everything given |
| DV-P7 | a fingerprint depends on the injected key and the unit, and does not print | ignores the key, or hashes only the kind of device |

## Test plan, fuzz, hostile, proofs, coverage

- Unit tests per rule above, including a typical printer string
  `MFG:Acme;CMD:ACME-RASTER;MDL:LP-800;CLS:PRINTER;CID:Acme Label Printer;`.
- E4: parsing (whole, truncated and framed), applying, fingerprinting and `BoundedText`
  construction; 100,000 cases, 4 KiB input, 1 MiB heap.
- Hostile: no `;`; 33 fields; 257-byte field; only separators; non-UTF-8 and
  control bytes; duplicate keys; lookalike and zero-width spellings; oversized
  public fields.
- Proofs: none; the mapping is `not-yet-provable` (byte-string loops).
- Coverage 95% of branches.
