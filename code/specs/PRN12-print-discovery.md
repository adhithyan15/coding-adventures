# PRN12 — `print-discovery`: finding devices and choosing a driver

| Field | Value |
|---|---|
| Crate | `print-discovery` |
| Layer | L4, beside the drivers |
| Parent | [PRN00](PRN00-composable-print-stack.md). Uses [PRN02](PRN02-printer-model.md), [DIO06](DIO06-device-identity.md), DIO00, USB00, USB03 |
| Status | Build: registry and USB source (wave G, milestone 1). IPP, DNS-SD and BLE sources specified only |
| `no_std` | `no_std + alloc`, `#![forbid(unsafe_code)]` |

## Purpose

Turns "what is attached or reachable" into `DeviceIdentity` values, and matches
each to the one driver that should handle it, without any driver knowing how it
was found. A new printer family is a new factory added by the program; nothing
here changes.

## Dependencies and capabilities

`printer-model`, `device-identity`, `device-link`, `mono-clock`,
`usb-host-core`, `usb-printer-class`. Dev: `usb-host-fake`, `brother-ql-driver`, `test-bootstrap`.
`required_capabilities.json`: `"capabilities": []` (the `UsbHost` is injected).

## API

```rust
pub trait Discoverer { fn scan(&mut self, wait: Wait) -> Result<Vec<DeviceIdentity>, DiscoverError>; }
// `Match`, `LinkOpener` and `DriverFactory` are declared in `printer-model`
// (PRN02) and re-exported here. `Match` is ordered: later is stronger.
// `WrongMode` means: mine, but presenting as something else.
pub struct DriverRegistry { /* explicit list, at most 32 */ }
impl DriverRegistry {
    pub fn register(&mut self, f: Box<dyn DriverFactory>) -> Result<(), RegistryError>;
    pub fn select(&self, id: &DeviceIdentity) -> Result<usize, SelectError>;
    pub fn open(&mut self, id: &DeviceIdentity, links: &mut dyn LinkOpener)
        -> Result<Box<dyn PrintDevice>, SelectError>;
}
pub enum SelectError { NoDriver, Ambiguous, WrongMode(&'static str), Open(OpenError) }
pub enum DiscoverError { Usb(UsbError), Timeout, Protocol }
pub fn device_key(id: &DeviceIdentity, hash: &dyn Fn(&[u8]) -> [u8; 32]) -> DeviceKey;
```

### Errors

`OpenError` is declared in `printer-model` (PRN02), because `DriverFactory` and
`LinkOpener` return it. `RegistryError` is declared in this crate.

```rust
pub enum OpenError {
    NoLink(ConnectError),     // DIO00: no link could be made
    NotAPrinter(DeviceMode),  // the device presents no printer function
    NotSupported,             // this driver or opener cannot handle this identity
    Session(DeviceError),     // PRN02: the link opened, the device object did not
}
pub enum RegistryError { Full, DuplicateName }
```

| Variant | Produced by | When |
|---|---|---|
| `OpenError::NoLink` | `LinkOpener` | the transport fails: not found, busy, access denied, timeout, OS error |
| `OpenError::NotAPrinter` | `LinkOpener` | the transport finds no printer function (USB: `ClassError::NoPrinterInterface`) |
| `OpenError::NotSupported` | `LinkOpener` or `DriverFactory` | an address kind the opener cannot open, or an identity the factory does not take |
| `OpenError::Session` | `DriverFactory` | building the session or driver over the link fails |
| `RegistryError::Full` | `DriverRegistry::register` | 32 factories are already registered |
| `RegistryError::DuplicateName` | `DriverRegistry::register` | a factory with the same `name()` is registered |

The registry produces no `OpenError`; it wraps a factory's in
`SelectError::Open`. A wrong mode found by `probe` is `SelectError::WrongMode`,
before anything is opened. A device of another model is not an open error: it is
`FailureKind::WrongModel` at `start`.

Highest `Match` wins; two factories at the same highest level is `Ambiguous`,
never a silent first-wins. No registry is global.

`open` takes a `LinkOpener` rather than a link so that an exchange driver (IPP),
which has no byte link, can use its own injected HTTP connector. This is a
change from the memo forced by the PRN22 paper check.

`device_key` hashes make, model and serial (or, without a serial, the address),
so a device keeps its lane across re-plugging. A key derived from an address
changes if the address does; an application may assign keys instead. The serial
itself never appears in a key, a log or an error.

## USB source

1. Enumerate through `UsbHost`. For each device read descriptors.
2. A class 7 / subclass 1 interface: claim briefly, `GET_DEVICE_ID`, parse the
   response (USB03 framing, DIO06 text), release. `CMD:` tokens become `command_sets`; `MFG`,
   `MDL` become make and model.
3. No printer interface: report it only if the vendor/product is one a factory
   recognises as a wrong mode (`DeviceMode::MassStorage` for class 8).
4. A device that is claimed elsewhere (`Busy`) is reported with no device id,
   not omitted.

| Token in `CMD:` | Family |
|---|---|
| `PT-CBP` | Brother raster (PRN04) |
| `ESC/POS`, `ESCPOS` | PRN20 |
| `ZPL`, `EPL` | PRN21 |
| `PCL`, `POSTSCRIPT`, `PWGRaster`, `URF` | PRN23, PRN22 |

Token matching is case-insensitive on whole tokens. Many low-cost devices send
a poor or empty device id, so a program may also pin a driver to a device in its
configuration (the factory then reports `ExactModel` for it).

**Verified on hardware** (QL-800): printer mode `04f9:209b` with
`CMD:PT-CBP;MDL:QL-800`; Editor Lite mode `04f9:209e`, mass storage, no printer
interface. The QL factory
([PRN14](PRN14-brother-ql-driver.md)) answers `WrongMode { hint: "turn Editor
Lite off on the printer" }` for the latter. It is reported as
`ConnectionKind::WrongMode`, never as "no printer". The stack never switches a
device's mode.

`scan` performs no write to any printer's bulk endpoint.

## Other sources (specified only)

| Source | Identity from | Notes |
|---|---|---|
| DNS-SD (`_ipp._tcp`, `_ipps._tcp`, `_pdl-datastream._tcp`) | TXT `ty`, `pdl`, `UUID` | mDNS must first be lifted out of the `smart-home-*` crates into a standalone one |
| IPP | `Get-Printer-Attributes`: make-and-model, `document-format-supported`, `printer-device-id` (DIO06) | confirms and refines DNS-SD |
| BLE | advertised service UUIDs and name | a `PacketLink`; names are not identities |
| Serial, TCP 9100 | configuration only | nothing can be probed safely on a raw port |

Network answers are unauthenticated: they may suggest a device but must not by
themselves cause a queued job to be sent to a new address. A device first seen
on the network is used only once the application configures it.

## Fake

`FakeDiscoverer` (scripted identities and faults) and `usb-host-fake` with the
simulated QL in both modes.

## Properties

| ID | Property | Mutant it kills |
|---|---|---|
| PD-P1 | selection does not depend on registration order | first registered wins a tie |
| PD-P2 | a storage-mode QL yields `WrongMode`, and `scan` lists it | filters to class 7 only |
| PD-P3 | `device_key` is stable across bus re-enumeration when a serial exists, and no output contains the serial | keys on bus address |
| PD-P4 | `scan` sends no bulk OUT data | probes with a status request |

E4: descriptors and device ids (10,000 iterations, 4 KiB, 1 MiB). Hostile: 100
devices, huge or unterminated id strings, duplicate serials, a device vanishing
mid-probe. Proofs: none. Coverage 95%.

## Probe and guidance

Hosts must not hard-code printer instructions or printer logic. The crate
`printer-probe` is the one thing every host runs (a Linux service, Android, browser,
later Windows and macOS). It takes transport-neutral USB facts, the
`host-ports` `UsbFacts` type (ids, classes,
interfaces, maker and product names, the 1284 device ID, an optional status
reply) for every attached device and returns one report: `none`, `supported`,
`wrong_mode`, `needs_attention` or `unsupported`, with an ordered list of typed
advice values, `can_print` and which device it means. It holds no user-facing
text: the caller words the advice. Model-specific ids and the advice each model
needs live in its tables. There is no serial number field, and no `Debug` output
of the facts or the report contains the serial the device ID declares, even
when that ID is malformed (DIO06, "Serial numbers"). `ready` is true
only after a clean status reply; `can_print` without one means "may try", and
the print session still asks for status before the first job byte. Only the
QL-800 can print; QL-810W and QL-820NWB product ids are unverified. A Brother
disk with no printer interface is `wrong_mode` even when its product id is
unknown. Talking to the printer stays with the link layer (`device-link`).
