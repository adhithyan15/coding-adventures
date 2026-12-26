# USB03 — usb-host-fake and usb-printer-class

Parent: [PRN00](PRN00-composable-print-stack.md). Implements
[USB00](USB00-usb-host-core.md). Uses
[DIO00](DIO00-fault-plan-and-device-link.md) (`fault-plan`, `ByteLink`),
[DIO01](DIO01-mono-clock.md) (`MonoClock`, `Wait`),
[DIO06](DIO06-device-identity.md) (`DeviceIdentity`, `DeviceMode`, the 1284
device-ID parser).

Status: **build** (`usb-host-fake` wave C, simulated printer completed in wave
E; `usb-printer-class` wave D; milestone 1).

## Part A — `usb-host-fake`

### Purpose and layer

A seam-A backend that is all software: a simulated bus, scripted devices, a
generic printer-class device and a simulated label printer. `std`,
`#![forbid(unsafe_code)]`. Dependencies: `usb-host-core`, `fault-plan`,
`mono-clock`, `brother-ql-raster`, `print-raster`, `print-media`. It does not depend on
`usb-printer-class` or `print-session`, so it cannot share their bugs.
Capabilities: none.

```rust
pub struct FakeUsbHost { .. }
impl FakeUsbHost {
    pub fn new(clock: SimClock, faults: FaultPlan<FakeOp, FakeEffect>) -> Self;
    pub fn attach(&mut self, device: ScriptedDevice) -> DeviceId;
    pub fn detach(&mut self, id: DeviceId);
    pub fn control(&self) -> FakeControl;    // shared handle: assertions, attach/detach, state changes
}
impl UsbHost for FakeUsbHost { type Device = FakeUsbDevice; .. }

pub struct ScriptedDevice { pub device_descriptor: Vec<u8>, pub configuration: Vec<u8>,
    pub serial: Option<SerialNumber>, pub behaviour: Box<dyn DeviceBehaviour> }

/// The device side of USB. USB06 drives the same trait packet by packet.
pub trait DeviceBehaviour {
    fn control(&mut self, setup: SetupPacket, data: &mut [u8]) -> Result<usize, UsbError>;
    fn bulk_out(&mut self, ep: EndpointAddress, data: &[u8]) -> Result<(), UsbError>;
    fn bulk_in(&mut self, ep: EndpointAddress, buf: &mut [u8]) -> Result<usize, UsbError>;
    fn interrupt_in(&mut self, _ep: EndpointAddress, _buf: &mut [u8]) -> Result<usize, UsbError> { Err(UsbError::Stall) }
    fn interrupt_out(&mut self, _ep: EndpointAddress, _data: &[u8]) -> Result<(), UsbError> { Err(UsbError::Stall) }
    fn reset(&mut self);
}

/// Any class-7 device: the caller supplies ids, device-id string and behaviour.
pub fn printer_class_device(spec: PrinterClassSpec, behaviour: Box<dyn DeviceBehaviour>) -> ScriptedDevice;
/// Printer mode: 0x04F9:0x209B, interface 0 class 7/1/2, bulk OUT 0x02 and IN 0x81, 64 bytes.
pub fn ql800_printer_mode(config: SimPrinterConfig) -> (ScriptedDevice, SimPrinterHandle);
/// Mass-storage mode: 0x04F9:0x209E, one interface 8/6/0x50, no printer interface.
pub fn ql800_storage_mode() -> ScriptedDevice;
```

The printer-mode identities, class triple, endpoint addresses and packet size
are **verified on hardware**, as is the device id string
`MFG:Brother;CMD:PT-CBP;MDL:QL-800;CLS:PRINTER;CID:Brother LabelPrinter TypeE1;`
and port status `0x18`. Fixture serials are obviously artificial canaries
(`CANARY-SERIAL-0001`). Storage mode answers no printer requests.

`FakeUsbHost` implements `poll_event` with `DeviceTracker` and enforces the
USB00 rules, including the IN-buffer multiple and exclusive claim.

### Faults

```rust
pub enum FakeOp { Enumerate, PollEvent, Open, Claim, ControlIn, ControlOut,
    BulkIn, BulkOut, InterruptIn, InterruptOut, ClearHalt, Reset }
pub enum FakeEffect {
    AccessDenied, Busy, Stall, Timeout, Overrun, Protocol, EmptyRead,
    Disconnect { after: usize },   // bytes delivered first
    Short { max: usize },
    Reenumerate,                   // old id dies; same device under a new id
    Slow(Duration),
    Corrupt { offset: usize, mask: u8 },
}
pub enum PrinterEvent {            // queued on SimPrinterHandle
    CoverOpen, CoverClose, RemoveMedia, LoadMedia(Media),
    CoverOpenAfterLines(u32), MediaOutAfterLines(u32), CutterJamAfterLines(u32),
    CoolingAfterLines(u32), DropCompletion, DuplicateStatus, GarbageStatus, TurnOffAfterLines(u32),
}
```

A stalled endpoint stays stalled until `clear_halt`. `Overrun` returns
`Overflow`, discards the pending reply and (if `ClearHalt` is also faulted)
leaves the endpoint stalled. `Timeout` advances the `SimClock` by the call's
timeout. On `bulk_out` faults the device still receives the first `after` bytes,
so progress is genuinely ambiguous.

### Simulated printer

Feeds OUT bytes to `QlDecoder` ([PRN04](PRN04-brother-ql-raster.md)) and answers
status requests on bulk IN with 32-byte frames (split under `Short`). With
nothing pending a read returns `Ok(0)` at once, as the hardware does. Per page:
phase printing, then completed, then phase receiving, sent unsolicited after a
simulated delay. It records **complete** pages only, and only when no error is
set. An error event queues one error status and discards the open page. A decode
error queues a communication error. Like the real device it has no job queue,
job ids or history.

```rust
impl SimPrinterHandle {
    pub fn prints(&self) -> Vec<Raster>;      // completed pages (at most 100 kept)
    pub fn partial_lines(&self) -> u64;
    pub fn push(&self, event: PrinterEvent);
}
```

### Evidence (Part A)

| ID | Property | Mutant it kills |
|---|---|---|
| UF-P1 | with no faults, a valid job yields exactly its pages | drops the last line |
| UF-P2 | an injected fault surfaces as its documented `UsbError` | returns `Ok` after `Timeout` |
| UF-P3 | a detached or re-enumerated id is always `Disconnected`, and events say so | id reused |
| UF-P4 | nothing is printed while an error is set | checks errors only at job start |
| UF-P5 | a second claim of a held interface is `Busy` | claim counted, not held |

A sequence generator plus a model of claim, stall and connection state drives
the properties. E4 fuzz (semantic / black-box-uninstrumented): arbitrary
operation sequences and OUT bytes, 20,000 cases, no panic, bounded memory.
Hostile: zero-length writes, gigabyte `after`, 1000 attached devices. SAT/Warrant:
none worthwhile; `not-yet-provable` (stateful simulation). Coverage 95%.

## Part B — `usb-printer-class`

### Purpose and layer

The USB Printer Device Class over any `UsbDevice`: it turns an opened device
into a [`ByteLink`](DIO00-fault-plan-and-device-link.md) and a
`DeviceIdentity`, and says what kind of function a USB device is presenting.
Vendor neutral. `no_std + alloc`, `#![forbid(unsafe_code)]`. Dependencies:
`usb-host-core`, `device-link`, `mono-clock`, `device-identity`. It does not
depend on `printer-model` or anything above the link layer. Capabilities: none. Dev: `usb-host-fake`.

```rust
pub struct PrinterInterface { pub number: u8, pub alternate: u8, pub protocol: u8,
    pub bulk_out: EndpointDescriptor, pub bulk_in: Option<EndpointDescriptor> }
pub fn find_printer_interface(config: &ConfigurationDescriptor) -> Option<PrinterInterface>;

pub enum UsbFunction { Printer(PrinterInterface), MassStorage, FirmwareUpdate, Unknown }
pub fn classify(device: &DeviceDescriptor, config: &ConfigurationDescriptor) -> UsbFunction;

/// Pure: descriptors plus, when readable, the 1284 device id.
pub fn identify(info: &DeviceInfo, function: &UsbFunction, id: Option<&DeviceId1284>) -> DeviceIdentity;

pub struct PrinterLink<D: UsbDevice, C: MonoClock> { .. }
pub fn open_printer<D: UsbDevice, C: MonoClock>(device: D, info: &DeviceInfo, clock: C, epoch: u32)
    -> Result<(PrinterLink<D, C>, DeviceIdentity), ClassError>;
impl<D: UsbDevice, C: MonoClock> PrinterLink<D, C> {
    pub fn device_id(&mut self) -> Result<DeviceId1284, ClassError>;
    pub fn port_status(&mut self) -> Result<PortStatus, ClassError>;
    pub fn soft_reset(&mut self) -> Result<(), ClassError>;   // never automatic
}
impl<D: UsbDevice, C: MonoClock> ByteLink for PrinterLink<D, C> { .. }

pub struct PrinterSelector { pub vendor_id: u16, pub product_id: u16, pub serial: Option<SerialNumber> }
pub struct UsbPrinterConnector<H: UsbHost, C: MonoClock> { .. }   // implements DIO00 `Connector`

pub enum ClassError { NoPrinterInterface(UsbFunctionKind), Unidirectional, Usb(UsbError), BadDeviceId(IdResponseError) }
pub enum UsbFunctionKind { Printer, MassStorage, FirmwareUpdate, Unknown }
pub struct PortStatus { pub paper_empty: bool, pub selected: bool, pub not_error: bool }
/// Removes the USB length prefix, then calls DIO06 `parse_device_id`.
pub fn parse_device_id_response(response: &[u8]) -> Result<DeviceId1284, IdResponseError>;
pub enum IdResponseError { TooShort, BadLength, Id(IdError) }   // DeviceId1284, IdError: DIO06
```

`ClassError` holds no raw response bytes.

`identify` fills the [DIO06](DIO06-device-identity.md) record: `address` is
`Usb { bus_path }` rendered from `location` (never from a serial), `usb` holds
the vendor and product ids, the serial (from the descriptor, else from the
device id) is moved into `Redacted`, and device strings are cut to
`BoundedText`'s limit with control characters removed. At most 32 command sets
are kept.

### Interface choice and requests

Class 7, subclass 1; prefer protocol 2 (bidirectional) over 1; protocol 3
(IEEE 1284.4) is ignored. A candidate needs a bulk OUT endpoint. A protocol-1
interface or one without bulk IN still opens, with
`LinkProperties.direction = WriteOnly`; reads then return
`LinkError::Unsupported` and a caller that needs
replies reports `ClassError::Unidirectional`.

| Request | bmRequestType | bRequest | wValue | wIndex | wLength |
|---|---|---|---|---|---|
| GET_DEVICE_ID | `A1` | 0 | configuration index (from 0) | `number << 8 \| alternate` | 1024 |
| GET_PORT_STATUS | `A1` | 1 | 0 | number | 1 |
| SOFT_RESET | `21` | 2 | 0 | number | 0 |

**Port status** byte: bit 5 paper empty (1 = empty), bit 4 selected (1 =
selected), bit 3 not error (1 = no error). Other bits are ignored. A healthy
printer reads `0x18`. Many printers report this byte crudely, so the dialect's
status is preferred where one exists.

**Device id**: a 2-byte **big-endian** length that **includes those two bytes**,
then `KEY:VALUE;` pairs. This crate owns only that framing: a response shorter
than 2 bytes is `TooShort`, a length below 2 is `BadLength`, and a length longer
than received sets `truncated` and parses what arrived. The text is parsed by
`device-identity` ([DIO06](DIO06-device-identity.md)), which also keeps the
serial redacted.

### Mode detection

Many devices can present themselves as something other than their job: a label
printer as a removable disk, a board as a firmware-update device. `classify`
looks only at standard class codes, in this order: a usable printer interface
gives `Printer`; class `FE`/`01` gives `FirmwareUpdate`; class `08` gives
`MassStorage`; anything else `Unknown`. It sends no storage commands, claims
nothing that is not a printer interface and **never switches a device's mode**.
`identify` records the result in `DeviceIdentity.mode`. Knowing that a
particular vendor and product id is "my printer in the wrong mode" belongs to
that driver's factory ([PRN12](PRN12-print-discovery.md)), which
returns a hint; the user is told the device is in the wrong mode, never "no
printer".

### `ByteLink` behaviour

- `Wait::Until(t)` becomes the relative timeout `t - clock.now()`; none left
  means no I/O: `write` reports `Timeout` with `Exact(0)` and `read` returns
  `Err(LinkError::Timeout)` (DIO00 rule 3). `Wait::NoWait` uses the 1 ms floor.
- `write` calls `bulk_out` once. Its error becomes
  `WriteError { progress: AtLeast(transferred_at_least) }`; on `Stall` it clears
  the halt but **does not resend**.
- `read` always reads into an internal buffer whose size is a multiple of the
  max packet and serves the caller from it, so callers may pass any length. An
  empty read (the device returned no bytes) gives `Ok(0)`. A transfer that times
  out with no data gives `Err(LinkError::Timeout)` under `Wait::Until` and
  `Ok(0)` under `NoWait`, as DIO00's `MemoryLink` does.
- `Disconnected` kills the link for good. A new one comes from the connector,
  which finds the device again by ids and serial (never by the old `DeviceId`)
  and raises `epoch`.
- `LinkProperties`: full duplex, `delivery = Acked` (the device accepted each
  completed transfer, which does not mean it printed).
- `close` releases the interface and is idempotent.

### Evidence (Part B)

| ID | Property | Mutant it kills |
|---|---|---|
| PC-P1 | a framed id parses to the same result as its text alone (DIO06) | keeps the length prefix in the first key |
| PC-P2 | any response bytes return, within limits | slices by the claimed length |
| PC-P3 | the link preserves byte order for any caller buffer sizes | discards buffered tail |
| PC-P4 | a failed write never increases the bytes sent afterwards | resends after `clear_halt` |
| PC-P5 | every `bulk_in` the fake sees has a multiple-of-packet length | forwards the caller's buffer |
| PC-P6 | a canary serial from any source reaches no `Debug` or error output | keeps `SN` in `fields` |
| PC-P7 | `classify` returns `Printer` exactly when a usable printer interface exists | storage checked first |

- E4 fuzz (semantic / black-box-uninstrumented): `parse_device_id_response`, `classify`
  over fuzzed configurations, link operation sequences with faults; 100,000
  cases for the parsers, 20,000 for sequences.
- Hostile: id lengths 0, 1, 65535; no bulk IN; duplicate interfaces;
  alternate settings only; composite printer plus storage.
- SAT/Warrant: port-status decoding and request packing, exhaustive over 256
  values. Fallback `proved-over-model`; parser `not-yet-provable`.
- Fake: `usb-host-fake` with the faults above.
- Coverage 95%.

## Device-ID parsing is shared (2026-12-23)

`GET_DEVICE_ID` bytes are parsed by `usb-wire`
(`parse_device_id_response`); the unframed grammar
(`parse_device_id_text`) is what [DIO06](DIO06-device-identity.md)
`device-identity` uses. No crate writes a second 1284 parser.

The contract of those two functions ([USB00](USB00-usb-host-core.md) lists the
rest of `usb-wire`):

- A response under 2 bytes is `TooShort`; a length below 2 is `BadLength`; a
  length beyond what arrived sets `truncated`; bytes past the length are not
  parsed.
- Text over 65,535 bytes is `TooLong`. Only the first 1,024 bytes and 32 pairs
  are kept, and more sets `truncated`.
- A part with no colon or an empty key is `BadText`, unless the text is already
  truncated, when it is skipped. Padding is trimmed from keys and values;
  control characters, line separators and bidirectional controls inside become U+FFFD; non-UTF-8 bytes become U+FFFD.
- Serial numbers are looked for in every byte received, including past the
  announced length, and withheld from `Debug` wherever they appear (DIO06's
  canonical form), as is any value holding the first four characters of one.
  If anything was cut (by the sender, the announced length or a limit),
  `Debug` also redacts the last pair. If there is too much to search, or more than 32 serials,
  everything is withheld.
- PC-P1, PC-P2 and PC-P6 above are tested in `usb-wire` for this part.
