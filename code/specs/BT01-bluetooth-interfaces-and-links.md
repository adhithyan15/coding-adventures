# BT01 — Bluetooth interfaces, links and printer profiles

Parent: [BT00](BT00-bluetooth-overview.md). Status: **specified only**. It
replaces the `BleGattIo` shape assumed by [DIO04](DIO04-ble-link.md); DIO04's
rules on the link still hold.

## `bt-core` traits

`no_std + alloc`, `#![forbid(unsafe_code)]`, capabilities `[]`. Every blocking
call takes a `mono_clock::Wait`; there is no unbounded wait and no thread,
executor or callback in the interface. Events are **pulled** from bounded queues.

```rust
pub trait Adapter {
    fn state(&mut self) -> Result<AdapterState, BtError>;  // Absent, Off, On, Unauthorized, Resetting
    fn set_power(&mut self, on: bool, wait: Wait) -> Result<(), BtError>;  // may be Unsupported
    fn next_event(&mut self, wait: Wait) -> Result<Option<AdapterEvent>, BtError>;
}

pub trait BleCentral {
    type Gatt: GattClient;
    fn start_scan(&mut self, filter: &ScanFilter) -> Result<(), BtError>; // service UUIDs, name prefix
    fn next_advertisement(&mut self, wait: Wait) -> Result<Option<Advertisement>, BtError>;
    fn stop_scan(&mut self) -> Result<(), BtError>;
    fn connect(&mut self, peer: &PeerId, wait: Wait) -> Result<Self::Gatt, BtError>; // new epoch
}

pub trait GattClient {
    fn discover(&mut self, wait: Wait) -> Result<GattTable, BtError>;   // bounded
    fn mtu(&self) -> Option<u16>;                                        // None: assume 23
    fn read(&mut self, c: CharId, buf: &mut [u8], wait: Wait) -> Result<usize, BtError>;
    fn write(&mut self, c: CharId, value: &[u8], mode: WriteMode, wait: Wait)
        -> Result<(), BtError>;                                          // WithResponse | WithoutResponse
    fn subscribe(&mut self, c: CharId, kind: SubscribeKind, wait: Wait) -> Result<(), BtError>; // Notify | Indicate
    fn unsubscribe(&mut self, c: CharId, wait: Wait) -> Result<(), BtError>;
    fn next_notification(&mut self, buf: &mut [u8], wait: Wait)
        -> Result<Option<(CharId, usize)>, BtError>;
    fn security(&self) -> LinkSecurity;                                  // may be Unknown
    fn disconnect(&mut self) -> Result<(), BtError>;                     // idempotent
}

pub trait GattServer {   // the peripheral role
    fn register(&mut self, service: &ServiceDef, wait: Wait) -> Result<(), BtError>;
    fn advertise(&mut self, adv: &AdvertisingData, wait: Wait) -> Result<(), BtError>;
    fn stop_advertising(&mut self) -> Result<(), BtError>;
    fn next_event(&mut self, wait: Wait) -> Result<Option<ServerEvent>, BtError>;
        // Connected(CentralId), Write{central, char, value}, Read{central, char, reply},
        // Subscribed, Unsubscribed, Disconnected(CentralId)
    fn notify(&mut self, c: CharId, value: &[u8], wait: Wait) -> Result<(), BtError>; // may reach all subscribers
    fn disconnect(&mut self, central: CentralId) -> Result<(), BtError>;
}
pub trait BlePeripheral: Adapter + GattServer {}

pub trait ClassicConnector {
    type Link: ByteLink;
    fn inquire(&mut self, wait: Wait) -> Result<Vec<ClassicDevice>, BtError>; // may be Unsupported
    fn connect(&mut self, peer: &PeerId, service: RfcommService, wait: Wait)
        -> Result<Self::Link, BtError>;                                       // channel number or SPP lookup
}

pub trait Bonds {
    fn state(&mut self, peer: &PeerId) -> Result<BondState, BtError>; // None, Bonded, Unknown
    fn forget(&mut self, peer: &PeerId) -> Result<(), BtError>;
}
```

`PeerId` is an opaque backend string (some systems hide addresses and give a
per-host identifier), so it must not be copied between machines. `BtError`
covers adapter state, `Timeout`, `Disconnected`, `Busy`, `NotBonded`,
`AuthRequired`, `NotFound`, `ProfileMismatch`, `TooLarge`, `Unsupported`,
`Os(code)`; it never carries peer bytes. A consumer takes only the traits it
needs (the onboarding code takes `GattServer`, not an adapter).

## Mapping to device links

A successful `connect` is one **epoch**. After `Disconnected` the object is
dead; only the layer owning job state asks a `Connector` for another, and a new
epoch never resumes a job (DIO00 rule 1).

| Source | Becomes | `max_payload` | `delivery` |
|---|---|---|---|
| RFCOMM channel | `ByteLink` | — | `Buffered` |
| GATT write with response + notify | `PacketLink` | `min(MTU - 3, profile chunk)`, 20 if unknown | `Acked` |
| GATT write without response + notify | `PacketLink` | same | `Unacked` |

`PacketStream` then makes a byte stream, so **printer dialects and
`print-session` are unchanged**. Over `Unacked` it must be the explicit
`PacketStream::new_lossy` (DIO02 rule 3), and only for a profile tested to
tolerate it.

### Flow control

A write without response has no acknowledgement, and a cheap printer's buffer
overflows silently. The profile picks one:

| Pacing | Behaviour |
|---|---|
| `EveryWithResponse` | **default**: each chunk acknowledged |
| `Window { n }` | `n - 1` without response, then one with response as a barrier |
| `Delay { micros }` | fixed gap, through `Pacer`; least safe |
| `Credit { characteristic }` | the printer notifies how many chunks it can take; the writer blocks at zero, until the deadline |

`Window` and `Delay` report `Unacked`. No link retries a write. A printer with no
status channel gives `Direction::WriteOnly`, so a job can end only as `Sent`,
awaiting confirmation (PRN00 outcomes).

## Printer profiles: data, not code

```rust
pub struct BlePrinterProfile {
    pub name: &'static str,
    pub advertised_name_prefixes: &'static [&'static str], // a hint only
    pub service: Uuid,
    pub write: Uuid,
    pub status_notify: Option<Uuid>,
    pub write_mode: WriteMode,
    pub max_chunk: u16,
    pub pacing: Pacing,
    pub dialect: DialectId,          // which StreamDialect speaks through it
    pub evidence: Evidence,          // Untested | FromDocumentation | Tested { note }
}
```

Profiles live in a reviewed `const` table; a person may also supply one in a
configuration file, parsed strictly. UUIDs are **never guessed**: a peer that
does not match gives `ProfileMismatch`. Matching a profile does not identify a
device. No vendor profile is written until one has been tried on hardware.

## Message framing

`bt-msg`, for protocols of our own (not printers): whole messages over any
`PacketLink`.

| Fragment | Size | |
|---|---|---|
| channel | 1 | chosen by the client; lets several subscribers ignore each other |
| message sequence | 1 | wraps |
| flags | 1 | bit 0 first, bit 1 last; others zero |
| index | 1 | 0, 1, 2 ... |
| total length | 2, first fragment only | little-endian, at most the caller's limit (default 2048) |
| payload | rest | |

Fragments must arrive in index order. A gap, repeat, wrong total, new sequence
mid-message, reserved bit or missed reassembly deadline (5 s) discards the
message and reports it; framing never retransmits. A fixed number of channels
(default 2) is reassembled at once. At MTU 23 a fragment carries 14 bytes of the
first and 16 of later ones. Properties: round trip for every MTU; no allocation
from the declared length beyond the limit; any damaged sequence yields an error
or the original, never a different message (mutant: index check removed).
