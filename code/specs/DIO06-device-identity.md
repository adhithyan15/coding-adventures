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
/// UTF-8, at most 128 bytes, control characters rejected.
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
    pub model: Option<BoundedText>,
    pub command_sets: Vec<BoundedText>,   // at most 32: 1284 CMD:, IPP formats, DNS-SD pdl
    pub usb: Option<UsbIds>,
    pub serial: Option<Redacted>,
    pub uuid: Option<[u8; 16]>,
    pub mode: DeviceMode,
}

pub struct DeviceId1284 { pub manufacturer: Option<String>, pub model: Option<String>,
    pub command_sets: Vec<String>, pub fields: Vec<(String, String)>,
    pub serial: Option<Redacted>,
    pub truncated: bool }               // set by a transport that received less than announced
/// Parses the `KEY:VALUE;` text, without any transport framing.
pub fn parse_device_id(text: &[u8]) -> Result<DeviceId1284, IdError>;
pub enum IdError { TooLong, Malformed }
```

## Parsing rules

Input is at most 65,535 bytes (`TooLong`). The rest is `usb-wire`'s: only the
first 1,024 bytes and 32 pairs are kept (`truncated` set beyond that); keys
compare case-insensitively (`MFG`/`MANUFACTURER`, `MDL`/`MODEL`,
`CMD`/`COMMAND SET`, the first such key wins); non-UTF-8 bytes and control
characters become U+FFFD; empty segments are skipped; a segment without `:` or
with an empty key is `Malformed` (ignored if the text is truncated). Padding
(spaces, NULs, other controls, a BOM) is removed from both ends of keys and
values. `IdError` holds no input bytes.

## Serial numbers

Text is compared in canonical form: letters and digits only, upper case. A
serial key is one whose canonical form contains `SERIAL` or is `SN`, `SER`,
`SERN`, `SERNUM`, `SERNO`, `CSN` or `USN`. Its value goes into `serial` (cut to
`BoundedText`'s limit) and appears in `fields` as `<redacted>`. A serial of at
least four canonical characters is also withheld wherever else it, or its first four
characters (a cut copy), appears:
`manufacturer` and `model` become `None`, matching command sets are dropped,
matching field keys and values become `<redacted>`. `Debug` of
`DeviceIdentity` and `DeviceId1284` checks every text field and the address
again (the fields are public) and never prints the UUID.

Limits: a serial that is under no serial key cannot be recognised; a standalone
`BoundedText` or `DeviceAddress` does not know it holds one.

## Fake

None needed: pure data. Tests build identities and ID strings directly.

## Properties

| ID | Property | Mutant it kills |
|---|---|---|
| DV-P1 | `parse_device_id(format(id)) == id` for every valid id | splits a value on the second `:` |
| DV-P2 | any input returns, within 64 KiB of allocation | allocates from a count in the input |
| DV-P3 | `Debug` and `Display` of any identity or parsed id never contain the serial, over generated serials with padding, mixed case, separators and UTF-16 | derives `Debug` on `Redacted`, or keeps `SN` in `fields` |
| DV-P4 | `BoundedText` never holds a control character or more than 128 bytes | checks characters instead of bytes |

## Test plan, fuzz, hostile, proofs, coverage

- Unit tests per rule above, including the hardware-verified string
  `MFG:Brother;CMD:PT-CBP;MDL:QL-800;CLS:PRINTER;CID:Brother LabelPrinter TypeE1;`.
- E4: `parse_device_id` and `BoundedText` construction; 100,000 cases, 4 KiB
  input, 1 MiB heap, 1,000,000 steps.
- Hostile: no `;`; 33 fields; 257-byte field; only separators; non-UTF-8 and
  control bytes; serial key repeated.
- Proofs: none; the mapping is `not-yet-provable` (byte-string loops).
- Coverage 95%.
