# RAD02: radio chip ports — HCI, frames, flash, clock, entropy

| Field | Value |
|---|---|
| Subject | the narrow ports between our portable code and a radio chip or an operating system, so that both implement the same traits |
| Issue | [#23395](https://github.com/adhithyan15/coding-adventures/issues/23395). Tracking: [#23381](https://github.com/adhithyan15/coding-adventures/issues/23381) |
| Builds on | [RAD00](RAD00-radio-stacks.md) (stacks and port sketches), [RAD01](RAD01-simulated-air.md) (simulated air), [PRV00](PRV00-device-provisioning.md) (provisioning's storage, clock, entropy and Wi-Fi needs), [DIO00](DIO00-fault-plan-and-device-link.md) (`fault-plan`, links), [DIO01](DIO01-mono-clock.md) (clock), [DQ00](DQ00-record-log.md) (log medium), [VER00](VER00-verified-shipping-program.md) section 8.6.4 |
| Crates | `radio-ports`, `flash-port`, `entropy-port` (traits and types), `hci-h4` (framing), `radio-fake` (fakes) |
| Status | **Specification only.** No crate named here exists. No driver has been written and nothing has been run on hardware |

Some documents under "Builds on" may merge after this one; until then those
links do not resolve.

## 1. What and why

RAD00 promises that an application cannot tell whether an operating system or
our own stack is underneath. The same promise must hold one layer down: our
stacks, provisioning and storage must not be able to tell whether a chip's
vendor driver, our own register-level driver, an operating system or a fake is
underneath.

This spec settles the traits that RAD00 sketched, adds the storage, clock and
entropy ports, and states exactly what each implementation must do when things
go wrong.

| Port | Implemented by an operating-system adapter | Implemented on bare metal | Fake |
|---|---|---|---|
| `HciPort` | plug-in controller over serial or USB | in-memory controller interface; chip bus; our own link layer | `FakeController` |
| `WifiStation` | the system network service | vendor driver; chip firmware; our MLME and supplicant | `FakeStation` |
| `WifiAccessPoint` | the system network service | vendor driver; chip firmware | `FakeAccessPoint` |
| `NetDevice` | absent: the system owns IP | vendor driver; chip firmware; our 802.11 stack | `FakeNetDevice` |
| `Wifi80211Port` | a monitor-capable interface, tools only | open-MAC driver | `FakeRadio80211` |
| `Ieee802154RadioPort` | a plug-in radio over serial, later | register driver; vendor driver | `FakeRadio154` |
| `FlashRegion` | a file-backed adapter | chip flash | `FakeFlash` |
| `MonoClock`, `Pacer`, `Alarm` | the system monotonic clock | a hardware counter and timer | `SimClock`, `FakeAlarm` |
| `Entropy` | the system random source | chip noise source with health tests | scripted and failing sources |

An implementation that cannot do something returns `Unsupported`. It never
pretends success. One conformance suite per port runs against the fake and, by
hand, against each real implementation.

`RadioPhyPort` (the port under a link layer we write ourselves) keeps RAD00's
sketch and is settled with [#23404](https://github.com/adhithyan15/coding-adventures/issues/23404),
when there is a driver to shape it.

## 2. Rules for every port

1. **`no_std`, no allocation required.** Traits and types use caller buffers and
   fixed-size values. `#![forbid(unsafe_code)]` for port, codec and fake
   crates; `unsafe` lives only in adapter crates.
2. **Pulled, never calling back.** A driver that receives callbacks or
   interrupts copies into a fixed queue; the port is read from it.
3. **Every call that can block takes `Wait`** (DIO01), including flash calls,
   `fill`, `set_filter` and `set_tx_power`. There is no unbounded wait.
   `Wait::Until` in the past returns `Timeout` without touching hardware.
4. **One handle, one epoch.** After `Disconnected` (chip reset, firmware crash,
   removal, framing lost) every later call fails. A new handle comes from an
   opener held by the composition root; its epoch number is larger. Nothing is
   resumed or retransmitted across epochs.
5. **No vendor type and no chip assumption** in a signature. What the hardware
   does itself is reported as a capability record.
6. **Bounds are checked before hardware is touched**, and received lengths
   before any copy. A packet is never silently truncated.
7. **Queue overflow is never silent**: it is counted and reported, or ends the
   epoch where a lost item would corrupt protocol state. Completion events
   (`TxDone`, `EnergyDone`, `ScanDone`, `Joined`, `JoinFailed`, `Left`,
   `Stopped`) have reserved slots and are never dropped. Each event enum has
   `Overflow`; `NetDevice` exposes a drop counter.
8. **Errors carry no payload, address, SSID or secret.** `Debug` of port types
   does not print them.
9. **No borrowed memory outlives a call.** No implementation keeps a caller's
   pointer after return. DMA uses driver-owned buffers, or is stopped and
   confirmed stopped before return. Callbacks check length before copying, and
   are unregistered before their queue is reused; an old epoch's callback cannot
   feed a new one.

```rust
pub enum PortError {
    Timeout, Busy, TooLarge, BufferTooSmall { needed: usize },
    Unsupported, Denied, NotReady, Protocol, Disconnected, Hardware,
}
```

`Busy` means nothing was accepted and the caller may try again. `Timeout` from a
send means **in doubt** unless the port says it accepted nothing (a radio
`transmit` always says so, section 5).

## 3. `HciPort`

```rust
pub enum HciKind { Command, AclData, ScoData, Event, IsoData }
pub struct HciLimits { pub command: u16, pub acl: u16, pub sco: u16,
                       pub event: u16, pub iso: u16 }   // header included
pub trait HciPort {
    fn send(&mut self, kind: HciKind, packet: &[u8], wait: Wait) -> Result<(), PortError>;
    fn recv(&mut self, buf: &mut [u8], wait: Wait)
        -> Result<Option<(HciKind, usize)>, PortError>;
    fn limits(&self) -> HciLimits;
}
```

`send` is all or nothing. `send` requires the header length to equal
`packet.len()`, checked before writing; a mismatch is `Protocol` and nothing is
written. A partly written packet ends the epoch. A host may not send `Event`; a
port never returns `Command` to a host. `recv` with a short buffer returns `BufferTooSmall` and
keeps the packet.

### 3.1 Framing bounds

| Kind | H4 indicator | Header | Length field | Ceiling with header |
|---|---|---|---|---|
| Command | `0x01` | 3 | 1 byte at offset 2 | 258 |
| ACL data | `0x02` | 4 | 2 bytes at offset 2 | 4,096 |
| SCO data | `0x03` | 3 | 1 byte at offset 2 | 258 |
| Event | `0x04` | 2 | 1 byte at offset 1 | 257 |
| ISO data | `0x05` | 4 | low 14 bits at offset 2 | 4,096 |

Offsets count from the start of the packet, after the indicator. Two-byte
lengths are little-endian. Limits reported by a controller are clamped to these
ceilings before `limits()` returns them or a buffer is sized from them.

`hci-h4` is a sans-I/O framer; `H4Port<L: ByteLink>` wraps it as an `HciPort`.

- The declared length is checked against the ceiling and the configured limit
  **before** any byte of the body is stored. One fixed reassembly buffer.
- H4 has no way to resynchronise. An unknown or wrong-direction indicator, an
  oversize length, or a body that stops for 1 s ends the epoch (`Protocol`, then
  `Disconnected`). It never scans forward for something that looks like a
  packet.
- Recovery: reopen, discard pending input, send the controller reset command and
  accept only its completion, with a deadline. Discarding is bounded, before and
  after the command: at most 8,192 bytes and 1 s in all. Past either bound the
  open fails.
- A serial transport without hardware flow control reports that fact; an
  overrun is a framing error like any other.

**USB** carries each kind on its own endpoint; the transfer length must equal
the header's length, else `Protocol`. **Virtual HCI** (a controller in the same
chip) delivers whole packets by callback: the callback only copies into a fixed
ring; a "cannot send now" gate is `Busy`; a full receive ring ends the epoch,
because a lost event corrupts command and data credits.

## 4. Wi-Fi: station, access point, Ethernet frames

```rust
pub enum Security { Open, Wpa2Personal, Wpa3Personal }  // ordered, weakest first
pub enum Negotiated { Known { security: Security, protected_management: bool }, Unknown }

pub struct NetworkId { pub ssid: Ssid,      // 1 to 32 bytes
                       pub hidden: bool }   // probe for it by name
pub enum JoinFailure { NetworkNotFound, WrongCredentials, SecurityModeUnsupported,
                       ApRejected, ApCapacity, WeakSignal, LinkLost, RadioFault,
                       Timeout }
pub enum Confidence { Reported, Inferred }

pub trait WifiStation {
    fn scan(&mut self, filter: &ScanFilter, wait: Wait) -> Result<(), PortError>;
    fn join(&mut self, network: &NetworkId, secret: &Secret, minimum: Security,
            wait: Wait) -> Result<(), PortError>;
    fn leave(&mut self, wait: Wait) -> Result<(), PortError>;
    fn next_event(&mut self, buf: &mut [u8], wait: Wait)
        -> Result<Option<StationEvent>, PortError>;
        // ScanEntry, ScanDone, Joined{negotiated},
        // JoinFailed{reason: JoinFailure, confidence: Confidence}, Left{reason}, Overflow{dropped}
}
pub trait WifiAccessPoint {
    fn start(&mut self, config: &AccessPointConfig, wait: Wait) -> Result<(), PortError>;
    fn stop(&mut self, wait: Wait) -> Result<(), PortError>;
    fn next_event(&mut self, wait: Wait) -> Result<Option<AccessPointEvent>, PortError>;
        // Started{channel}, ClientJoined, ClientLeft, ChannelChanged, Stopped{reason},
        // Overflow{dropped}
}
pub trait NetDevice {
    fn send(&mut self, frame: &[u8], wait: Wait) -> Result<(), PortError>;
    fn recv(&mut self, buf: &mut [u8], wait: Wait) -> Result<Option<usize>, PortError>;
    fn link_up(&self) -> bool;
    fn dropped(&self) -> u32;                             // frames lost, saturating
    fn mac_address(&self) -> MacAddress;                 // redacted in Debug
}
```

- A full-MAC chip implements all three; `WifiFullMacPort` in RAD00 is that
  combination, not a fourth trait. Its driver value is consumed by `split()`,
  which returns separate station, access-point and `NetDevice` handles:

  ```rust
  pub trait WifiSplit {
      type Station: WifiStation;
      type AccessPoint: WifiAccessPoint;
      type Net: NetDevice;
      fn split(self) -> (Self::Station, Self::AccessPoint, Self::Net);
  }
  ```

  The handles are fed by bounded driver-owned queues and share one epoch. No
  read holds anything another handle needs, so a blocking station read cannot
  stall IP, and the holder of the frame handle has no join authority.
- The hidden flag is PRV00's (its `SetCredentials` message and store). The
  failure reasons carry PRV00's network error names, plus `RadioFault` and
  `Timeout`; `WrongCredentials` inferred from a timeout is `Inferred`. A refusal
  on security grounds is `SecurityModeUnsupported`.
- `join` returning `Ok` means the request was accepted. The result is exactly
  one of `Joined` or `JoinFailed`.
- A join never uses security below `minimum` (RAD-F5). The adapter refuses
  before sending credentials where possible. If the result is `Unknown`, below
  minimum, or WPA3 without protected management frames, it leaves and emits
  `JoinFailed`; `link_up` is never true and no frame passes (RAD-F12).
- Driver auto-reconnect is disabled.
- `WEP`, `TKIP` and WPS have no value in `Security` and cannot be requested.
- Frames are Ethernet II without check sequence, 14 to 1,514 bytes. `send` `Ok`
  means the driver holds the frame, nothing more. With the link down, `send` is
  `NotReady`.
- At most 64 scan entries per scan; SSIDs are bytes. `AccessPointConfig` carries
  SSID, channel, `Open` or `Wpa2Personal`, and at most 4 clients.
- On a single radio the access point may be forced to the joined network's
  channel. That is reported as `ChannelChanged`, and clients may drop
  (PRV00 PF-N6).
- Neither a vendor driver nor an operating system persists credentials given to
  `join`. Each is configured not to; a vendor driver that cannot be is erased by
  the adapter, and an operating-system service that cannot be told not to makes
  `join` `Unsupported`. Only the credential store persists them (PRV-P21).

PRV00's `NetworkJoin` is built from `WifiStation`, `NetDevice` and an IP stack;
over an operating system it is built from `WifiStation` and the system's own
addressing. Its SoftAP transport uses `WifiAccessPoint` and `NetDevice`.

## 5. 802.11 and 802.15.4 frame radios

```rust
pub trait Ieee802154RadioPort {
    fn set_channel(&mut self, channel: u8, wait: Wait) -> Result<(), PortError>;   // 11 to 26 at 2.4 GHz
    fn set_tx_power(&mut self, deci_dbm: i16, wait: Wait) -> Result<i16, PortError>;  // returns applied
    fn set_filter(&mut self, filter: AddressFilter, wait: Wait) -> Result<(), PortError>;
    fn set_pending(&mut self, source: PendingSource, pending: bool, wait: Wait) -> Result<(), PortError>;
    fn set_pending_all(&mut self, all: bool, wait: Wait) -> Result<(), PortError>;
    fn set_state(&mut self, state: RadioState, wait: Wait) -> Result<(), PortError>;
    fn state(&self) -> RadioState;                                                  // Off, Idle, Receive
    fn transmit(&mut self, frame: &[u8], options: TxOptions, wait: Wait) -> Result<TxId, PortError>;
    fn energy_scan(&mut self, duration: Duration, wait: Wait) -> Result<(), PortError>;
    fn next_event(&mut self, buf: &mut [u8], wait: Wait)
        -> Result<Option<RadioEvent>, PortError>;
    fn capabilities(&self) -> RadioCaps;
}
```

`Wifi80211Port` is RAD00's trait with the same `set_tx_power`, `set_state`,
`state`, `TxId` and event rules added.

```rust
pub enum RadioEvent {
    Received { len: u16, rssi: i8, quality: u8, at: Option<Ticks>, fcs_ok: bool,
               acked_pending: Option<bool> },  // pending bit sent in our ACK, if known
    TxDone { id: TxId, outcome: TxOutcome, retries: u8, frame_pending: bool },
    EnergyDone { rssi: i8 },
    Overflow { dropped: u32 },
}
pub enum TxOutcome { Acknowledged, NoAck, ChannelBusy, SentNoAckRequested, Aborted }
pub struct TxOptions { pub ack_requested: bool, pub deadline: Ticks }
pub enum PendingSource { Short { pan: u16, address: u16 }, Extended([u8; 8]) }
```

- **Exactly one `TxDone`** for every accepted `transmit`, also after an abort by
  `set_state` or `set_channel`; after a chip reset the epoch ends instead and
  every outstanding frame is in doubt. One frame is outstanding at a time unless
  the capability record says more.
- `transmit` returning an error accepted nothing. An accepted frame without
  `TxDone` by `TxOptions.deadline` ends the epoch.
- `Acknowledged` is reported only if an acknowledgement matching the frame was
  received. It means the next hop's radio received it, not that any layer above
  acted on it.
- The capability record states who does each of: acknowledging received frames,
  waiting for acknowledgements and retrying, carrier sense (CSMA-CA), frame
  check sequence, encryption, address filtering, timestamps. A step done twice
  or by nobody is a conformance failure.
- Where the chip does not acknowledge in hardware and software cannot meet the
  standard's turnaround time, the adapter reports `Unsupported` for that mode.
- Frames: 802.15.4 at most 127 bytes; 802.11 at most 2,346. A frame with a bad
  check sequence is not delivered on the data path.
- **Regulatory.** These rules cover every transmitting adapter: frame radio,
  station, access point and HCI controller. A real-radio adapter is constructed
  with a region and a power limit; there is no default, and without them it
  refuses to transmit. Channels outside the region are `Denied`; power is
  clamped down, never up, and the applied value is returned or reported. Where
  firmware or the operating system enforces the limits, the adapter passes them
  down and reports the step `not-ours`; where nothing can apply them, it refuses
  to transmit.

### 5.1 The frame-pending bit (802.15.4 indirect transmission)

A sleepy child polls its parent with a data request. The frame-pending bit in
the acknowledgement tells it to stay awake (set) or sleep (clear). The
acknowledgement leaves one turnaround after the poll (12 symbols, 192
microseconds at 2.4 GHz), too soon for code that pulls events. So the port
holds the answer in advance:

- **Who sets the bit** is whoever sends the acknowledgement: the radio hardware
  from its own table, or the adapter's receive interrupt from a driver-owned
  table, inside the turnaround. Never the MAC above the port, in reply to
  `Received`. The capability record says which.
- A frame from a source gets the bit **set** if that source is in the table or
  `set_pending_all(true)` is in force. An adapter that can tell data requests
  apart may limit this to them.
- A change applies to every frame whose reception starts after the call returns
  `Ok`. A poll that overlaps the call may get either value. So the MAC sets the
  entry **before** it treats a frame as queued for the child, and clears it only
  when nothing is left for that child. If `acked_pending` shows a clear bit
  while data is waiting, the data stays queued for the next poll.
- **Bound.** The capability record gives the table size for short and for
  extended addresses, each at most 128. A full table returns `TooLarge` and is
  unchanged; the MAC then uses `set_pending_all(true)` until the entry fits.
  Nothing is evicted silently.
- **Wrong in the safe direction.** A new epoch starts with `set_pending_all`
  true. A set bit with nothing waiting only keeps a child awake for its bounded
  wait; a clear bit with data waiting delays that data by a poll interval or
  more.
- With no table, or where the bit cannot be set in time per source,
  `set_pending` is `Unsupported` and every data request is answered with the bit
  set. A radio that cannot even do that reports sleepy children `Unsupported`.
- The MAC keeps indirect data only until its persistence deadline, then reports
  it undelivered.

## 6. Flash

### 6.1 The port

```rust
pub struct FlashGeometry {
    pub blocks: u16,            // erase blocks in this region
    pub block_bytes: u32,       // erase granularity
    pub program_bytes: u16,     // program granularity and alignment
    pub programs_per_unit: u8,  // 1: a unit may not be programmed again before erase
    pub erased: u8,             // 0xFF or 0x00
    pub endurance: u32,         // rated erase cycles per block; 0 = unknown
}
pub trait FlashRegion {
    fn geometry(&self) -> FlashGeometry;
    fn read(&mut self, offset: u32, buf: &mut [u8], wait: Wait) -> Result<(), FlashError>;
    fn blank_check(&mut self, offset: u32, len: u32, wait: Wait) -> Result<bool, FlashError>;
    fn program(&mut self, offset: u32, data: &[u8], wait: Wait) -> Result<(), FlashError>;
    fn erase(&mut self, block: u16, wait: Wait) -> Result<(), FlashError>;
    fn sync(&mut self, wait: Wait) -> Result<(), FlashError>;
}
pub enum FlashError { OutOfRange, Unaligned, NotErased, VerifyFailed,
                      ReadFailed, WriteProtected, Timeout, Hardware }
```

Offsets are relative to the region. An operation that would leave it, overflow
or break alignment is refused before any hardware access. `program` and `erase`
are durable when `sync` returns. A `program` or `erase` that returns `Timeout`
is interrupted in the sense of 6.2, and the adapter has stopped the operation,
and any DMA, before returning, or ends the epoch.

`blank_check` says whether every byte of a range reads as erased. Blank and
unreadable are reported differently: a range that cannot be read is
`ReadFailed`, never blank.

### 6.2 What a power cut may leave

Code above the port may assume **only** this:

| Interrupted | May be left |
|---|---|
| `program` | each bit of the units being programmed is the old or the new value, and may read differently on later reads; other units are unchanged |
| `erase` | the block holds any values, including values that read as erased but are not reliably erased; other blocks are unchanged |

So a block or unit is never trusted merely because it reads as erased: it is
erased again in this run before it is programmed. Unless a chip's documentation
says otherwise, assume no more atomicity than this.

### 6.3 Wear

Endurance is finite. Layers above write at a bounded rate and rotate blocks.
`program` and `erase` are verified by reading back; a persistent `VerifyFailed`
is reported as worn or broken storage, not retried forever (3 attempts). A retry
erases before reprogramming (it never reprograms a unit). Verify bypasses caches.
On many chips, code runs from the same flash: an erase can stall the processor
and interrupts for milliseconds. An adapter states its worst case, and a radio
stack must not erase while it holds a deadline shorter than that.

### 6.4 Atomic records: the rotating store

`RotatingStore<F: FlashRegion>` is portable code over the port, used by PRV00's
credential store (whose section 10 gives the slot layout). One store holds one
record.

The store rotates over at least three slots in disjoint erase blocks. A write or
scrub targets a slot holding neither of the two newest valid records; older
slots are erased only after the new one is synced and verified. Open never
erases the only other valid record.

A slot is read as **blank** (it reads as erased throughout), **valid** (its
record passes its integrity check, which detects torn writes, not tampering) or
**invalid** (anything else). `ReadFailed` on one slot makes that slot invalid,
not the open fatal. Each record carries a generation number. The **current**
record is the valid slot with the highest generation.

1. **Format and reset**: Format (factory, or physical reset of an unformatted or
   corrupt store) erases all slots and writes empty generation 1. Reset of a
   healthy store writes empty current+1, then erases older slots. Blank means
   `Unformatted`, never empty. Blank or corrupt attempts storage refuses
   handshakes. A torn format reads `Corrupt` (`Unformatted` if nothing was
   programmed); repeat the reset. After a format there is always at least one
   valid slot, so a torn first real write is not mistaken for corruption.
2. **Write**: erase the target slot (unless erased successfully earlier in this
   run), program the current generation plus one, sync, read back, compare; only
   then erase the older slots. Read-back bypasses caches. If erasing old slots
   fails after the new one verified, the write is committed and the fault
   reported (an old record may remain on flash).
3. **Open**: if any slot other than the current one is not blank, an earlier
   write did not finish. **Scrub**: rewrite the current record by step 2 with
   the current generation plus **two**, so that marginal bits do not decide
   later. A write adds one and a scrub adds two, so a torn slot that becomes
   readable later cannot hold different content at the same generation as
   another. Two valid slots that do so anyway are `Corrupt`. If the scrub itself
   fails, open returns the current record and reports the fault.
4. No valid slot and not all blank: `Corrupt`. All blank: `Unformatted`.
   Neither is silently treated as empty.
5. A generation that would overflow is `Corrupt`, not a wrap.

A [DQ00](DQ00-record-log.md) `LogMedium` over flash is a second portable layer
on the same port; it must complete an interrupted erase before its first read,
as DQ00 requires. Board VM program storage and bonds may use either.

Encryption at rest, secure elements and anti-rollback counters are not part of
this port. Where a platform lacks them, reports say `not-live`.

## 7. Clock and timers

`MonoClock`, `Pacer`, `Ticks` and `Wait` are DIO01's, unchanged. There is **no
wall clock** on this path: nothing here may ask for the date.

```rust
pub trait Alarm {
    fn set(&mut self, at: Ticks) -> Result<(), PortError>;  // one pending alarm; replaces it
    fn cancel(&mut self);
    /// Sleeps until the alarm, the wake flag or `wait`; says whether the alarm fired.
    fn wait(&mut self, wait: Wait) -> Result<bool, PortError>;
}
pub struct ClockCaps { pub resolution: Duration, pub drift_ppm: u32,
                       pub counts_in_sleep: bool }
```

- `now` never decreases. A narrow hardware counter is extended to 64 bits by an
  interrupt or a read at least twice per wrap period, safe against a wrap
  between reading the two halves.
- An alarm never fires early. A time already past fires at once.
- Ports set a latched wake flag; `wait` returns at once if it is set; spurious
  wakes are allowed. An event that arrives between a poll and the sleep is
  therefore not slept through.
- If the counter stops in deep sleep, the adapter says so and either keeps the
  device out of that sleep while a deadline is pending, or accounts for the time
  from a second timer. It never lets a deadline silently stretch.
- If `counts_in_sleep` is false and suspension is possible, detected resume
  expires all deadlines.
- Ticks are never persisted (DIO01).
- A hardware watchdog, fed only by the main loop, resets the device if a vendor
  call never returns. The watchdog uses an independent timer.

## 8. Entropy

```rust
pub trait Entropy {
    /// Fills all of `out`, or fails and leaves `out` zeroed.
    fn fill(&mut self, out: &mut [u8], wait: Wait) -> Result<(), EntropyError>;
}
pub enum EntropyError { NotReady, HealthFailed, Unavailable, Timeout }
```

- It fails closed: no partial output, no fallback source, no seed from time,
  addresses or uninitialised memory.
- Source mode is checked on every fill. A chip adapter returns `NotReady` unless
  the noise source is enabled in a mode its vendor documents as random (on some
  chips that needs the radio or a dedicated source to be on).
- **Health tests** on raw samples, before any conditioning: the repetition count
  test (RCT) and the adaptive proportion test (APT) of NIST SP 800-90B section
  4.4, with cutoffs derived from a stated entropy estimate per sample. RCT and
  APT run continuously on every raw sample used; start-up samples (a run of at
  least 1,024) are discarded.
- Output comes from a named conditioner or deterministic random bit generator
  (DRBG) with stated entropy input and reseed interval. Failed reseed or health
  test wipes state and fails. The failure latches until the adapter is reopened,
  which runs start-up again.
- Where raw samples are unobservable, the adapter states what it relies on and
  reports `raw samples not observable` in its assurance report; an OS adapter
  relies on the OS source and returns `NotReady` until it is seeded.
- Passing health tests does not establish that the source is good; it detects
  gross failure.

`Entropy` is shared by RAD00 and PRV00. Deterministic sources exist only in
test builds, under a name that says `Insecure`.

## 9. Capabilities and attenuation (VER00 section 8.6.4)

A port value **is** the capability. Reusable crates receive it as an argument and
can reach no hardware any other way.

- Only adapter crates construct real ports, and only the composition root calls
  them, with the narrowest scope: one peripheral, one serial port, one flash
  region, one region-and-power limit.
- **Attenuation.** A `FlashRegion` can be split into disjoint sub-regions, which
  consumes the parent, or wrapped read-only. Flash splits are block-aligned and
  exclude code and boot areas. A radio handle can be wrapped to narrow channels,
  cap power, or receive only. Narrowed radios also restrict filter (no
  promiscuous mode), scan and key install. A station can be pinned to a network
  and interface; an access point to configurations; `NetDevice` is separable
  from join authority. A wrapper never widens and gives no access to what it
  wraps.
- Handles are not `Clone`, not serialisable, and cannot be built from an
  address, path or number by a library. A library's manifest says what it
  accepts.
- Adapter crates contain `unsafe` or link foreign code. By VER00 section 8.6.3
  they are **not confined in production**, and their reports say so. A linked
  vendor library can reach all memory; ports do not protect against it.
- By default no vendor library is linked (RAD-F22). Each adapter that needs one
  waits for the owner-approved exception and names it.
- The capability taxonomy (spec 13) has no category for radio, USB, serial or
  raw flash. Adapters are not declared pure; the taxonomy is extended before
  they ship.

| Crate | `required_capabilities` |
|---|---|
| `radio-ports`, `flash-port`, `entropy-port`, `hci-h4`, `radio-fake`, `RotatingStore` | `[]` |
| serial or USB HCI adapter | read and write of the one device it is given |
| chip radio adapter | the one radio peripheral (taxonomy extension needed) |
| operating-system network adapter | the one interface, through the system network service (taxonomy extension needed) |
| flash adapter | read and write of exactly its region (bare metal: extension needed; file-backed: `fs:read`, `fs:write` on the one file) |
| clock adapter | `time:read`, `time:sleep` |
| entropy adapter | `rand:read` |

## 10. Vendor boundary per target

| Target | Below our ports (not ours) | Ours above them |
|---|---|---|
| ESP32 family | Wi-Fi MAC and PHY libraries; Bluetooth controller library; normally the supplicant | HCI host; IP; provisioning; storage logic |
| Pico W class (CYW43439) | chip firmware: 802.11, supplicant, Bluetooth controller | bus driver, HCI host, IP, provisioning |
| nRF52840 | none for Bluetooth LE and 802.15.4 once our drivers exist; a third-party controller image over HCI before that | from registers upward |
| Operating system | drivers and firmware | what sits above the port used |

See RAD00 section 5 for what is unconfirmed. A step done below a port is
`not-ours` in the assurance report, never `pass`. Bytes coming from a vendor
library are bounded and parsed like radio bytes.

## 11. Fakes, traces and conformance

- Every fake is driven by `fault-plan` and `SimClock`; radio fakes attach to
  RAD01's air. No test patches anything.
- `FakeFlash` models section 6.2 at bit level: torn program, torn erase, weak
  bits that change between reads, stuck bits, wear-out, and a count of every
  step so that a cut can be placed at each one, plus unreadable ranges and a
  read cache that verification must bypass.
- A recording wrapper exists for each port. Traces from real hardware are
  replayed against the fake ([#23401](https://github.com/adhithyan15/coding-adventures/issues/23401));
  a divergence fails the **fake**. Traces are reviewed for secrets, addresses
  and names before being committed. A fake never compared with a real trace is
  reported `not-live`.
- A conformance suite reports cases run, failed and not run. Zero cases run is a
  failure. It must reject the broken adapters kept beside it.

## 12. Fault matrix

Each row is tested for **handling** while the fault lasts and **recovery** after
it clears. A scripted fault that never fires fails the test.

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| CP-X1 | chip reset or removal during any call | `Disconnected`; every later call on the handle fails | reopen: larger epoch works |
| CP-X2 | call that never completes, including flash, `fill`, filter and power calls | `Timeout` by the deadline; vendor hang ends in watchdog reset | next call or reboot works |
| CP-X3 | event or receive queue overflow | counted `Overflow` or drop counter, or epoch ends where state would be corrupted; completion events kept | draining or reopening restores traffic |
| CP-X4 | call returns (timeout or error) with DMA or a callback still pending; callback from an old epoch; oversize callback length | DMA stopped and confirmed; caller's buffer never touched after return; old callback feeds nothing; length checked before copy | next call, or new epoch, gets only its own data |
| CP-H1 | H4 garbage, unknown or wrong-direction indicator | epoch ends; nothing delivered | reopen and reset the controller |
| CP-H2 | length above the ceiling; controller reports limits above it | refused before buffering; limits clamped | as CP-H1 |
| CP-H3 | truncated packet, stalled body, byte-by-byte delivery | complete packet or timeout; never partial | next packet decodes |
| CP-H4 | controller stops accepting; serial overrun | `Busy` then deadline; overrun is a framing error | resumes or reopens |
| CP-H5 | USB length mismatch; full virtual-HCI ring | `Protocol`; epoch ends | reopen |
| CP-H6 | header length differs from `packet.len()`; write fails part way | mismatch refused before writing; partial write ends the epoch | a correct packet sends; reopen after a partial write |
| CP-H7 | endless or slow input during the reset after reopen | open fails at the byte or time bound | a quiet, healthy controller opens |
| CP-W1 | join timeout, wrong secret, network absent | exactly one `JoinFailed` with a reason | correct join works |
| CP-W2 | access point offers weaker or unknown security, or WPA3 without protected management frames | refused before credentials where possible, else left; `JoinFailed`; link never up, no frame passes | a matching network joins |
| CP-W3 | disconnection, forged deauthentication, channel move | `Left`, link down, `send` is `NotReady` | rejoin works |
| CP-W4 | disconnection or driver restart, with auto-reconnect or stored settings available | nothing rejoins by itself; nothing persisted by driver or system | caller rejoins |
| CP-W5 | access point stops; forced channel change; client churn | events reported; client limit held | restart works |
| CP-W6 | oversize or short Ethernet frame, either direction | refused or dropped and counted | next frame passes |
| CP-R1 | acknowledgement lost, forged or late | `NoAck`; never `Acknowledged` without a match | next transmit acknowledged |
| CP-R2 | channel always busy | `ChannelBusy` after bounded tries | clear channel: sends |
| CP-R3 | missed or duplicate completion interrupt | no `TxDone` by `TxOptions.deadline` ends the epoch; never two `TxDone` | reopen |
| CP-R4 | state or channel change with a frame outstanding | one `TxDone { Aborted }` | next transmit works |
| CP-R5 | bad check sequence, truncated or oversize receive | not delivered | next good frame delivered |
| CP-R6 | channel outside region, power above limit, no region, on any transmitting adapter | `Denied`, clamped down, or refused to transmit | allowed values work |
| CP-R7 | pending bit wrong: clear with data waiting (child sleeps), or set with nothing waiting (child stays awake); table full; table lost on reset | clear: `acked_pending` seen, data kept to its persistence deadline, then reported undelivered; set: the child's wait is bounded and it sleeps; full or new epoch: bit set for all | table rewritten: the next poll gets the right bit, data is delivered, the child sleeps again |
| CP-F1 | power cut at every program and erase step | old or new record, never a mix or neither | open succeeds and scrubs |
| CP-F2 | weak bits: a slot valid on one read, not the next | another valid slot is used, or the current record is rewritten | stable after scrub |
| CP-F3 | program or erase verify failure; worn block | typed error after 3 attempts; old record current | healthy region works |
| CP-F4 | one slot corrupt; all corrupt; all blank; format cut at every step | another used; `Corrupt` or `Unformatted`, never empty; handshakes refused | physical reformat, repeated if cut |
| CP-F5 | out-of-range, unaligned, overflowing offsets; write-protected | refused before hardware | a valid call works |
| CP-F6 | weak new slot, power cut at every scrub step | old or new record; the only other valid record is never erased | a later open succeeds and scrubs |
| CP-F7 | `ReadFailed` on one slot; erase of an old slot fails after the new one verified; stale read cache | that slot invalid, open proceeds; write committed and fault reported; verify reads the medium | healthy region works |
| CP-T1 | counter wrap, including between reading halves | time keeps increasing | |
| CP-T2 | missed or late alarm interrupt; counter stops in sleep; suspend and resume | deadline checked against `now`, or expired on resume; never early, never lost | alarms work again |
| CP-T3 | clock stalls | retry counts still end every loop | resumes |
| CP-T4 | wake raised between poll and sleep; spurious wake | `wait` returns at once; the caller re-polls and tolerates a wake with nothing to do | next sleep works |
| CP-E1 | source off, not ready, or slow | `NotReady` or `Timeout`; output zeroed | source ready: works |
| CP-E2 | stuck or heavily biased samples | `HealthFailed`, state wiped, latched | reopen with a good source: works |
| CP-E3 | failure part way through a fill | nothing usable returned | next fill after recovery is complete |
| CP-E4 | entropy lost mid-run: source leaves its random mode, samples stick, or a reseed fails | that fill and later ones fail; state wiped; no output from stale state | reopen with a restored source: works |

## 13. Properties

Each is a test with a `cfg(test)` mutant that must make it fail.

| Id | Property | Mutant it must kill |
|---|---|---|
| CP-P1 | after `Disconnected`, every operation on that handle fails | handle reconnects silently |
| CP-P2 | `Busy` means nothing was accepted | partial send then `Busy` |
| CP-P3 | every call returns by its deadline | loop ignores `Wait` |
| CP-P4 | the H4 framer gives the same packets for any split of the input | state reset between reads |
| CP-P5 | no H4 input panics, over-reads or stores more than the limit | length checked after copy |
| CP-P6 | after a framing error nothing further is delivered in that epoch | scans for the next indicator |
| CP-P7 | a too-small receive buffer loses no packet | truncates |
| CP-P8 | a join never completes below the minimum security | `Unknown` accepted |
| CP-P9 | every accepted join ends in exactly one result | both `Joined` and `JoinFailed` |
| CP-P10 | every accepted transmit ends in exactly one `TxDone` or the epoch, by its deadline | abort without `TxDone` |
| CP-P11 | `Acknowledged` implies a matching acknowledgement was received | reported on send completion |
| CP-P12 | no real adapter (station, access point, HCI controller or frame radio) transmits without a region and limit, or above it | default region |
| CP-P13 | no flash operation leaves the region | unchecked addition of offsets |
| CP-P14 | a block is erased in this run before it is programmed | blank check trusted |
| CP-P15 | after a cut at any step, `RotatingStore` yields the old or the new record | erases the older slots before verifying |
| CP-P16 | a formatted store never reads as corrupt or unformatted after cuts alone | no format record |
| CP-P17 | an interrupted write is scrubbed on open | current record left beside a non-blank slot |
| CP-P18 | `now` never decreases across wraps | high word read once |
| CP-P19 | an alarm never fires early | deadline rounded down |
| CP-P20 | `fill` is complete or `out` is all zero | returns a partial buffer |
| CP-P21 | a health failure latches | cleared by the next good sample |
| CP-P22 | attenuated handles cannot exceed or recover the parent's scope | wrapper exposes the inner handle; narrowed radio still allows promiscuous filter |
| CP-P23 | errors and `Debug` text hold no payload, address, SSID or secret | derived `Debug` |
| CP-P24 | nothing touches a caller's buffer after return, and no old callback feeds a new epoch | DMA left running after `Timeout`; callback left registered |
| CP-P25 | an HCI packet is written whole with a matching length, or the epoch ends | writes before comparing lengths; continues after a partial write |
| CP-P26 | a completion event is never dropped | overflow drops the newest event whatever its kind |
| CP-P27 | `link_up` is true only after the negotiated security passed; nothing rejoins by itself | link raised before the check; auto-reconnect left on |
| CP-P28 | open and scrub never erase the only other valid record (CP-F6) | erases the other slot first |
| CP-P29 | cuts alone never leave two valid slots with different content at one generation | scrub adds one, not two |
| CP-P30 | no output follows loss of the source's random mode or a failed test or reseed | mode checked only at open |
| CP-P31 | a write is reported committed only after read-back from the medium matches | verify skipped, or served from a cache |
| CP-P32 | a wake raised before `wait` is not lost | flag cleared on entry to `wait` |
| CP-P33 | a blocked read on one split handle does not stall another | one lock held across a blocking read |
| CP-P34 | after `set_pending` returns `Ok`, and in a new epoch or with a full table, no source with data waiting is acknowledged with the bit clear | new epoch starts clear; full table silently drops an entry |

CP-P4, P13, P15 and P18 are candidates for exhaustive or proved checks; the
rest are property tests. Fuzz the H4 framer, the slot decoder and each port
driven by byte-decoded operation sequences.

## 14. Which issue implements which port

| Issue | Delivers | Ports implemented | Uses |
|---|---|---|---|
| [#23361](https://github.com/adhithyan15/coding-adventures/issues/23361) | serial and USB controller transports, fake controller | `HciPort` | `ByteLink` |
| [#23396](https://github.com/adhithyan15/coding-adventures/issues/23396) | ESP32 virtual HCI adapter | `HciPort` | |
| [#23397](https://github.com/adhithyan15/coding-adventures/issues/23397) | ESP32 Wi-Fi adapter | `WifiStation`, `WifiAccessPoint`, `NetDevice` | |
| [#23398](https://github.com/adhithyan15/coding-adventures/issues/23398) | ESP32 platform | `FlashRegion`, `MonoClock`, `Pacer`, `Alarm`, `Entropy` | `RotatingStore` |
| [#23399](https://github.com/adhithyan15/coding-adventures/issues/23399) | ESP32-C6 provisioning firmware | none new: the composition root | all of the above |
| [#23400](https://github.com/adhithyan15/coding-adventures/issues/23400) | emulator lane, no radio | runs `FlashRegion`, clock and `NetDevice` suites on emulated hardware | |
| [#23401](https://github.com/adhithyan15/coding-adventures/issues/23401) | trace conformance | recording wrappers; checks the fakes | |
| [#23402](https://github.com/adhithyan15/coding-adventures/issues/23402) | spike: own supplicant | reports whether `Wifi80211Port` (or EAPOL over `NetDevice` plus key install) is possible | |
| [#23403](https://github.com/adhithyan15/coding-adventures/issues/23403) | CYW43439 adapter | `HciPort`, `WifiStation`, `WifiAccessPoint`, `NetDevice` | chip bus port, specified there |
| [#23404](https://github.com/adhithyan15/coding-adventures/issues/23404) | nRF52840 controller recipe, later our link layer | `HciPort` over serial; later `RadioPhyPort` | |
| [#23416](https://github.com/adhithyan15/coding-adventures/issues/23416) | nRF52840 802.15.4 driver | `Ieee802154RadioPort` | `MonoClock`, `Alarm` |
| [#23417](https://github.com/adhithyan15/coding-adventures/issues/23417) | ESP32-C6/H2 802.15.4 adapter | `Ieee802154RadioPort` | |

nRF52840 flash, clock and entropy adapters have no issue yet.

## 15. What this does not claim

- Nothing is implemented, verified or run on hardware.
- The trait signatures are the contract's shape; the first implementation may
  refine names, and then updates this file.
- Flash, radio and entropy fakes are models. Their fidelity is evidence only
  where a recorded hardware trace or measurement supports it.
- Chip behaviour (turnaround times, atomicity of programming, noise source
  modes, endurance) is to be confirmed from each chip's documentation before an
  adapter relies on it.

## 16. Divergences and open questions

**Divergences**

1. RAD00 sketches `WifiFullMacPort` as one trait; here it is `WifiStation`,
   `WifiAccessPoint` and `NetDevice`, so an operating system can implement the
   control part alone.
2. RAD00 names `KeyStore` and `RadioStore`; they are layers over `FlashRegion`
   (section 6) or an operating-system store, not chip ports.
3. Earlier PRV00 drafts keep each record in two slots and call both blank
   "empty". Section 6.4 rotates at least three slots, formats the store first
   and reports blank as `Unformatted`. PRV00 section 10 must use the same
   wording; where they differ, section 6.4 governs.

**Follow-up for RAD00.** Its port sketches need the signatures settled here:
`transmit` returns a `TxId` and takes a deadline in `TxOptions`; the 802.15.4
port adds `set_pending` (section 5.1); calls that can
block, including `set_filter`, take `Wait`; `WifiFullMacPort` becomes the split
of section 4. This file does not edit RAD00.

| Question | Default until decided |
|---|---|
| link a vendor library for the ESP32 adapters | no, until the owner approves (RAD-F22) |
| `RadioPhyPort` signature | settled with #23404 |
| nRF52840 platform adapters (flash, clock, entropy) | file an issue before #23416 ships |
| 802.11 key install and EAPOL on vendor drivers | unknown until #23402 |
