# USB00 — usb-host-core

Parent: [PRN00](PRN00-composable-print-stack.md). Builds on D12. Related:
[USB01](USB01-usb-host-macos.md)–[USB07](USB07-usb-hcd-bare-metal.md).

Status: **build** (wave A, needed for milestone 1). The byte layouts and their
parsers are built in `usb-wire`; `usb-host-core` (types and traits) is
specified here and not yet built.

## Purpose and layer

The vocabulary every USB piece in this repository shares: descriptor parsers,
setup packets, errors, and the `UsbHost` / `UsbDevice` traits (**seam A**). It
is the lowest layer a class driver (printer, serial, storage) sees.

## USB in five sentences

A USB **device** is always passive: the **host** starts every exchange. A device
describes itself with **descriptors**, small binary records that list its
**interfaces** (one function each, such as "printer") and their **endpoints**
(numbered one-way pipes). Data moves in **transfers**: *control* (setup and
questions), *bulk* (large data, no timing promise), *interrupt* (small messages
polled at a fixed interval) and *isochronous* (audio and video, not used here).
Before a device can be used the host must **enumerate** it: reset it, give it an
address, read its descriptors and select a configuration. An endpoint that
refuses answers **STALL** and stays refused until the host clears it.

## What "USB without an OS" means

On a laptop the operating system enumerates devices and owns the USB hardware;
a program asks it to move bytes. On a small board there may be no operating
system at all, only a program and a chip that can put packets on the wire.
"Without an OS" therefore means that every piece of USB *knowledge*
(descriptors, enumeration, request sequencing, class requests, error recovery)
is our own `no_std` code, and what lies underneath is only a way to move
transfers. An OS backend is one such way; a host-controller chip is another.

```text
 class drivers    usb-printer-class, (cdc-acm), device-mode detection       no_std
 ---- seam A ----  UsbHost / UsbDevice (this spec): an addressed, configured device
    usb-host-macos   usb-host-linux   usb-host-windows   usb-host-fake
    usb-host-stack (USB05, ours, no_std): enumeration and everything above the chip
 ---- seam B ----  UsbHostController (USB05): ports and pipes
    usb-hcd-fake (USB06)    max3421e / dwc2 / rp2040 / PIO-USB (USB07)
```

A class driver written against seam A runs unchanged on a Mac and on a
microcontroller. Note that "no OS" is about the *host* side only: the printer on
the other end of the cable is the same device either way.

## Crate

`usb-host-core`: `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`. No
dependencies (dev: `test-bootstrap`). `required_capabilities.json` declares an
empty capability list: the crate performs no I/O.

Version 1 covers control, bulk and interrupt transfers, and attach/detach
events. No isochronous transfers, asynchronous submission queues or power
management.

## Types and traits

```rust
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DeviceId(pub u64);       // opaque; changes when a device re-enumerates

/// A USB serial number. Identifies one physical unit, so it is private data.
/// `Debug` prints `SerialNumber(<redacted>)`; there is no `Display`.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct SerialNumber(/* private String */);
impl SerialNumber {
    pub fn new(text: String) -> Option<Self>;   // None if empty or over 126 UTF-16 units
    pub fn expose(&self) -> &str;               // the only way out; callers must not log it
}

#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub id: DeviceId,
    pub vendor_id: u16, pub product_id: u16,
    pub class: u8, pub subclass: u8, pub protocol: u8,
    pub location: u32,              // opaque port position, backend-defined
    pub serial: Option<SerialNumber>,
}

pub trait UsbHost {
    type Device: UsbDevice;
    fn devices(&mut self) -> Result<Vec<DeviceInfo>, UsbError>;   // at most 128
    fn open(&mut self, id: DeviceId) -> Result<Self::Device, UsbError>;
    /// The next attach or detach, or None. Never waits for one.
    fn poll_event(&mut self) -> Result<Option<HostEvent>, UsbError>;
}

#[derive(Clone, Debug)]
pub enum HostEvent {
    Attached(DeviceInfo),
    Detached(DeviceId),
    Missed { count: u32 },          // the queue overflowed: call devices() and resynchronise
    AttachFailed { location: u32 }, // something is plugged in but would not enumerate
}

pub trait UsbDevice {
    fn device_descriptor(&self) -> &DeviceDescriptor;
    fn active_configuration(&mut self, timeout: Duration) -> Result<ConfigurationDescriptor, UsbError>;
    fn claim_interface(&mut self, number: u8, alternate: u8) -> Result<(), UsbError>;
    fn release_interface(&mut self, number: u8) -> Result<(), UsbError>;
    fn control_in(&mut self, setup: SetupPacket, buf: &mut [u8], timeout: Duration) -> Result<usize, UsbError>;
    fn control_out(&mut self, setup: SetupPacket, data: &[u8], timeout: Duration) -> Result<usize, UsbError>;
    fn bulk_in(&mut self, ep: EndpointAddress, buf: &mut [u8], timeout: Duration) -> Result<usize, UsbError>;
    fn bulk_out(&mut self, ep: EndpointAddress, data: &[u8], timeout: Duration) -> Result<(), OutError>;
    fn interrupt_in(&mut self, ep: EndpointAddress, buf: &mut [u8], timeout: Duration) -> Result<usize, UsbError>;
    fn interrupt_out(&mut self, ep: EndpointAddress, data: &[u8], timeout: Duration) -> Result<(), OutError>;
    fn clear_halt(&mut self, ep: EndpointAddress) -> Result<(), UsbError>;
    fn reset(&mut self) -> Result<(), UsbError>;
}

#[derive(Debug)]
pub struct OutError { pub error: UsbError, pub transferred_at_least: usize }

#[derive(Debug)]
pub enum UsbError {
    NotFound, AccessDenied, Busy, Stall, Timeout, Disconnected, Overflow,
    Protocol,          // corrupted or impossible traffic on the bus
    NotClaimed, InvalidArgument, Unsupported, Descriptor(DescriptorError), Os(i64),
}

pub struct EndpointAddress(pub u8);   // bit 7 = IN, bits 3..0 = number
impl EndpointAddress { pub fn is_in(self) -> bool; pub fn number(self) -> u8; }

pub struct SetupPacket { pub bm_request_type: u8, pub b_request: u8,
    pub w_value: u16, pub w_index: u16, pub w_length: u16 }
impl SetupPacket {
    pub fn to_bytes(self) -> [u8; 8];          // little endian
    pub fn from_bytes(b: [u8; 8]) -> Self;
    pub fn is_in(self) -> bool;                // bit 7 of bm_request_type
}

/// True when `len` is a non-zero multiple of `max_packet`. Shared by every backend.
pub fn valid_in_length(len: usize, max_packet: u16) -> bool;
```

Timeouts are relative `core::time::Duration`s: operating systems take relative
timeouts, so backends need no clock. Layers that hold absolute deadlines
([DIO01](DIO01-mono-clock.md)) convert at their edge (USB03).

### Attach and detach

`poll_event` is pull-based, like the event hub
([EVT00](EVT00-event-hub.md)): no callbacks, no threads, and it works in a
bare-metal main loop. Publishing `ConnectionEvent`s is the job of the layer
above; this crate does not depend on any hub.

- Devices already present when the host is built are reported as `Attached` by
  the first calls, so a consumer needs no separate initial scan.
- A device that left and returned between two calls is `Detached(old)` then
  `Attached(new)`, detach first, because ids are never reused.
- At most 256 events are queued. Overflow replaces them with one
  `Missed { count }`.
- The caller decides how often to call.

OS backends implement this by comparing snapshots, using one shared, pure helper
so the logic is written and tested once:

```rust
pub struct DeviceTracker { .. }
impl DeviceTracker {
    pub fn new() -> Self;
    pub fn observe(&mut self, snapshot: &[DeviceInfo]);   // queues the differences
    pub fn next_event(&mut self) -> Option<HostEvent>;
}
```

### Rules every backend and fake follows

Items marked (probe) were measured on a real label printer on macOS and are
normative.

1. A zero `timeout` is `InvalidArgument`. IOKit and usbfs read 0 as "wait
   forever", so a backend must never pass 0; durations round **up** to whole
   milliseconds and saturate at `u32::MAX`.
2. `control_in/out` require `setup.w_length == buffer length` and the direction
   bit to match the method, else `InvalidArgument`.
3. (probe) `bulk_in` and `interrupt_in` require a buffer that is a non-zero
   multiple of the endpoint's max packet size, else `InvalidArgument` **before**
   any I/O. A shorter buffer overruns: the reply is lost and the pipe stalls.
4. (probe) `Ok(0)` is a legitimate empty read, not end of stream and not an
   error. A device with nothing to say may complete a read at once with no
   bytes, so callers pace their own polling and bound it by a deadline **and** a
   poll count.
5. (probe) Overrun recovery: a backend that sees an overrun clears the
   endpoint's halt before returning `Overflow`. If clearing fails, later calls
   return `Stall` until the caller's `clear_halt` succeeds.
6. A stalled endpoint returns `Stall` until `clear_halt` succeeds. `clear_halt`
   resets both ends (device halt feature and host data toggle).
7. (probe) Claiming is exclusive. An interface held by anyone else is `Busy`.
   A backend does not seize it.
8. `bulk_out` and `interrupt_out` never retry. A backend may split a transfer
   into chunks (each a multiple of max packet); `transferred_at_least` counts
   completed chunks only.
9. Transfers on an unclaimed interface are `NotClaimed`. After `Disconnected`
   every call returns `Disconnected`. Dropping a device releases its claims.
10. (probe) **Serial numbers never leak.** They exist only inside
    `SerialNumber`. No error, `Debug` output, log line, diagnostic dump, fixture
    or golden file may contain one, including indirectly: operating-system
    property blobs can embed the serial inside unrelated binary fields, so
    backends read named properties only and never dump a property dictionary,
    raw registry value or serial string descriptor.

## Descriptor parsers

Two crates share this job. **`usb-wire`** owns bytes: layouts written as
[`command-stream`](BIN00-command-stream.md) schemas and the functions below.
**`usb-host-core`** owns the typed values the traits use, built from what
`usb-wire` returns:

```rust
pub struct DeviceDescriptor { bcd_usb, class, subclass, protocol, max_packet_size0,
    vendor_id, product_id, bcd_device, manufacturer_index, product_index,
    serial_index, num_configurations }
pub struct ConfigurationDescriptor { pub value: u8, pub interfaces: Vec<InterfaceDescriptor> }
pub struct InterfaceDescriptor { pub number: u8, pub alternate: u8, pub class: u8,
    pub subclass: u8, pub protocol: u8, pub string_index: u8, pub endpoints: Vec<EndpointDescriptor> }
pub struct EndpointDescriptor { pub address: EndpointAddress, pub transfer: TransferType,
    pub max_packet_size: u16, pub interval: u8 }
pub enum TransferType { Control, Isochronous, Bulk, Interrupt }
```

`DescriptorError` in `UsbError::Descriptor` is `command_stream::Error`: a byte
offset and a closed `ErrorKind`, never input bytes. `usb-host-core` re-exports
`usb-wire`'s `SetupPacket` and `configuration_total_length`.

### The `usb-wire` API contract

`no_std + alloc`, `#![forbid(unsafe_code)]`, depends only on `command-stream`,
capabilities `[]`. Every function is total: any input returns a value or a
typed error, with no panic, no recursion and no unbounded loop.

```rust
pub fn configuration_total_length(header: &[u8; 9]) -> Result<u16, Error>;
pub fn parse_configuration(buffer: &[u8]) -> Result<Tree<'_>, Error>;
pub fn parse_configuration_tolerant(buffer: &[u8]) -> Result<Tree<'_>, Error>;
pub fn parse_other_speed(buffer: &[u8]) -> Result<Tree<'_>, Error>;
pub fn parse_bos(bytes: &[u8]) -> Result<Tree<'_>, Error>;
pub fn parse_string(bytes: &[u8]) -> Result<DescriptorString, Error>;
pub fn parse_device_id_response(response: &[u8]) -> Result<DeviceId, IdError>;   // USB03
pub fn parse_device_id_text(body: &[u8], truncated: bool) -> Result<DeviceId, IdError>;
pub fn is_serial_key(key: &str) -> bool;
pub struct SetupPacket { .. }   // as above, plus parse(&[u8]), get_descriptor, get_device_id
// descriptors::{DEVICE, QUALIFIER, BOS_HEADER, ..}: Record; {BOS, CONFIGURATION,
// OTHER_SPEED, TOLERANT}: Schema (parse -> Tree, encode, describe). SETUP: Record.
```

- **Trees.** A `Tree` holds the records. A BOS container ID or a vendor's own
  record can identify one unit, so its `Debug` is a listing that shows byte
  runs by length only; `expose()` returns the records with their bytes.
- **Configurations.** Bytes past `wTotalLength` are ignored; fewer bytes than
  it says is `Truncated`. The tree lists the records in input order, the
  configuration first, each with its depth and parent. Unknown (class
  specific) records are kept as opaque bytes. The `CONFIGURATION`,
  `OTHER_SPEED` and `TOLERANT` schemas describe the layout for listing and
  encoding: they want exactly `wTotalLength` bytes and do not apply the
  interface limit, so untrusted bytes go through the functions.
- **Strict and tolerant.** The strict functions check `bNumInterfaces` and
  `bNumEndpoints` and refuse two descriptors for one (interface, alternate).
  The tolerant one does neither, for devices that miscount. Both check every
  length and field, and endpoint uniqueness.
- **Field checks beyond the standard's lengths**, in both modes:
  `bMaxPacketSize0` is 8, 9, 16, 32 or 64; `bNumConfigurations` is not 0;
  reserved bits of the configuration and endpoint attributes and address are
  as USB 2.0 says. A device that breaks them is refused.
- **Device and qualifier** descriptors are exactly their standard length
  (`DEVICE.parse_exact`, `QUALIFIER.parse_exact`).
- **BOS** (`parse_bos`) is exactly `wTotalLength` bytes and holds device
  capabilities only; anything else is `WrongType`.
- **Strings.** `bytes` is exactly the descriptor: `bLength` equals its length
  and is even. UTF-16LE, lone surrogates become U+FFFD. The result is a
  `DescriptorString`, whose `Debug` shows only a length; `expose()` reads it.
  String 0 (language ids) comes back as the same code units.
- **Device ids.** The framing and limits are USB03's. `DeviceId` redacts
  serial numbers in `Debug`; `pairs()` and `get()` return them to the caller.
  `IdError` is `TooShort`, `BadLength`, `BadText` or `TooLong` (over 65,535
  bytes of text) and holds no input bytes.

| Limit | Value |
|---|---|
| configuration total length | 9..=4096 |
| descriptors walked | 256 (BOS: 64) |
| interface descriptors (interfaces x alternates) | 64 |
| endpoints per alternate | 30 |

The walk advances by `bLength`. `bLength < 2` is `BadLength` (so it cannot
loop); past the end it is `Truncated`. An endpoint before any interface,
endpoint number 0, max packet size 0, or two equal addresses in one alternate
is an error.

## Evidence

| ID | Property | Mutant it kills |
|---|---|---|
| UC-P1 | parse(serialize(tree)) == tree (test-side serializer) | alternate setting read from the wrong offset |
| UC-P2 | every strict prefix of a valid configuration errors | trusts `wTotalLength` |
| UC-P3 | parsing terminates within a step budget for any bytes | advances by a constant on `bLength == 0` |
| UC-P4 | `from_bytes(to_bytes(s)) == s` | big-endian `w_value` |
| UC-P5 | no returned structure exceeds the limits | limit off by one |
| UC-P6 | a canary serial appears in no `Debug` output of any public value | derived `Debug` on `SerialNumber` |
| UC-P7 | replaying tracker events over the previous set yields the new snapshot | attach emitted before detach for a re-enumerated device |
| UC-P8 | `valid_in_length` is true exactly for non-zero multiples | accepts 0 |

UC-P1 to UC-P6 are tested in `usb-wire`; UC-P7 and UC-P8 belong to
`usb-host-core`.

- E4 fuzz (semantic / black-box-uninstrumented): in `usb-wire`, the tree
  schemas and parsers in one target and the records, strings, SETUP and device
  ids in another, 100,000 mutated inputs each in the release BUILD step (10,000
  in debug) under a heap budget; in `usb-host-core`, `DeviceTracker` snapshot
  sequences.
- Hostile inputs: `bLength` 0 and 1, `wTotalLength` 0 and 65535, odd string
  length, lone surrogates, too many interfaces, zero max packet size,
  10,000-entry snapshot.
- SAT/Warrant candidates: setup packet pack/unpack, endpoint address split,
  attribute bits to `TransferType`, fixed-offset field extraction,
  `valid_in_length` over `u16`. Fallback label: `proved-over-model`; the
  descriptor walk and tracker are `not-yet-provable` (unbounded loops over
  heap data).
- Fakes: none here; [USB03](USB03-usb-host-fake-and-printer-class.md) and
  [USB06](USB06-usb-hcd-fake.md) exercise the traits.
- Coverage target: 95% lines; branch coverage reported, ungated.
