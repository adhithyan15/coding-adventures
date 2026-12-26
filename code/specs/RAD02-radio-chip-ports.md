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
  `Ok`. A poll that overlaps the call may get either value. A frame counts as
  queued only after `set_pending` or `set_pending_all(true)` returned `Ok`;
  `Timeout` is not `Ok`. The MAC clears an entry only when nothing is left for
  that child. `set_pending_all(false)` is called only when every child with
  waiting data has its entry set, including after a new epoch. If `acked_pending` shows a clear bit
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
- **Polls and acknowledgements can be forged.** A poll is unauthenticated unless
  MAC security verified it. It never changes the pending table by itself; where
  security is required, an unverified poll releases nothing. Releases are
  rate-limited per child. `Acknowledged` is not proof the child received the
  data; delivery that matters is confirmed above the MAC.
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
                      ReadFailed, WriteProtected, Timeout, Disconnected, Hardware }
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
| `erase` | each bit of the block may read either value, and differently on later reads; so the block may read as erased without being reliably erased, and a block that was blank may read as garbage; other blocks are unchanged |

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

### 6.4 Atomic records: the rotating store (the storage rule)

This section is the single definition of the rule. Other specs (PRV00 section
10, the mesh frame-counter adapter) cite it and add only policy: which
`keep_fallback` value, payload format, and what their caller does with each
outcome. 6.4.11 holds the three profiles that other specs name: attempt
counts, the counter region and the replay-ceiling store. Where another text differs, this section governs.

`RotatingStore<F: FlashRegion>` is portable code over the port of 6.1. One store
holds **one record**: a byte string of bounded length, possibly empty. Two
records (configuration and attempts, say) are two stores in disjoint regions.

#### 6.4.1 What the store assumes about the flash

The argument in 6.4.9 rests on these and on nothing else. F4 and F5 restate the
table in 6.2 and add nothing to it: after an interrupted erase a bit may read
either way (some parts program every cell before they erase, so "old or
erased" would be false). F7 is therefore what keeps damage from passing for a
record or a mark. An adapter whose chip cannot support F1 to F7 says so, and
the store is then `not-live` on that chip.

| Id | Assumption |
|---|---|
| F1 | **Completed erase.** After `erase` returned `Ok`, `sync` returned `Ok` and `blank_check` of the whole block returned `true`, all in one run, every bit of the block reads erased on every later read, until that block is programmed. |
| F2 | **Programming has one direction.** `program` only moves bits away from the erased value. The store programs each unit at most once between erases, with one exception: a unit that reads erased may be programmed, even if an earlier interrupted program touched it (nothing can tell the two apart). |
| F3 | **Completed program.** After `program` and `sync` returned `Ok` and two reads from the medium both equal the data, the units read the same on every later read until their block is erased or programmed. |
| F4 | **Interrupted program** (power cut, `Timeout`, error return). Each bit of the units addressed reads as its old or its new value, and may read differently on each later read. No other unit changes. |
| F5 | **Interrupted erase.** Each bit of the block may read either value, and differently on each later read. So the block can read blank, invalid, or valid as the record that was there, changing between reads; marks of that record may read set or clear; a block that was blank may read as garbage. No other block changes. |
| F6 | **Isolation.** Slots are disjoint erase blocks; an operation on one block changes no other. One store handle owns the region; nothing else writes it. |
| F7 | **No forgery by accident.** Damage does not produce a body that passes the check of 6.4.2 unless that body was programmed there (for random bits, about 2^-32 per read), and does not make a mark read **set** unless that mark was programmed there (2^-8 per byte of the unit; a unit is at least 4 bytes). With F5 as weak as it is, this carries the argument: a slot reads valid only as a record some run finished programming into it. The check does not resist tampering. |

A fault that respects F1 to F7 is a **power-cut fault**: the guarantees of
6.4.9 hold for any number of cuts at any points. Anything else (a bit that
flips in a completed program, a stuck bit, an erase or program that fails, a
read that fails) is a **media fault**: the store detects it and reports it, and
the weaker guarantees of 6.4.10 apply.

#### 6.4.2 Slots, records and marks

A store has `N` slots, each one or more whole erase blocks, no two sharing a
block. `N >= 3` when `keep_fallback` is false and `N >= 4` when it is true
(6.4.7 says why); the counter region uses at least 5 (6.4.11).

```text
slot = body | padding (erased) | COMMIT | SEAL | BUSY pair[0..B)
body = magic (4) | format (1) | kind (1) | flags (1) | generation (u64)
       | length (u16) | payload | CRC-32 of all preceding body bytes
pair = strike unit | ack unit        B = all spare units of the slot, B >= 16
```

The body starts at the slot's first byte and fills whole program units. Each
**mark** is its own program unit at a fixed offset at the end of the slot, so a
mark is programmed without touching any unit programmed before it
(`programs_per_unit` may be 1). A mark reads **set** (every byte equals the
mark pattern: alternating `0x5A`, `0xA5` where erased is `0xFF`, the
complement where it is `0x00`), **clear** (the unit reads erased) or **torn**
(anything else). No single-bit change turns clear into set.

| Mark | Programmed | Means |
|---|---|---|
| COMMIT | last step of writing a record, after the body was synced and verified | the body is complete |
| SEAL | after every other slot was erased and verified blank | when this record was sealed, every other slot (bar the fallback) was reliably blank |
| BUSY pair | on the **source** record, before any other slot is touched: the strike unit, verified, then the ack unit, verified | an operation that touches other slots has started since SEAL |

**Why this detects torn programming.** On flash that programs bits one way
(F2), a cut leaves any mix of old and new bits (F4), and a mix can in
principle pass a checksum. So the checksum is not what detects a torn body:
COMMIT is. COMMIT is programmed only after the body was read back correct, and
its unit was erased earlier in the same run (F1), so a torn body always has a
clear COMMIT and is never valid. A torn COMMIT stands over a complete,
verified body, so a slot that reads valid never holds a mix: it holds exactly
one record that some run finished programming. The CRC-32 (reflected
polynomial `0x04C11DB7`, initial value and final XOR all ones) covers what
COMMIT cannot: bits that change after the write, and a record at the wrong
place. It catches every error of up to three bits and every burst of up to 32
bits at these lengths. `length` is checked against the slot capacity before
any byte is used. The payload is at most 8 KiB (and at most what the slot
holds), which keeps the body inside the length for which the three-bit claim
holds.

`flags` bit 0 is **doubt**: the record was written by a scrub, not by its
caller (6.4.5). Every other bit is zero; a record with another bit set is
invalid.

**Reading a slot.** Each slot is read twice from the medium. It is

- **blank**: `blank_check` of the whole slot is `true` both times;
- **valid**: two reads of the body and of COMMIT are identical, magic, format
  and kind match, `length` is in bounds, the CRC matches, COMMIT is set on
  both reads, and `generation mod N == slot index`;
- **unreadable**: a read returned `ReadFailed` (or any error);
- **invalid**: anything else, including two reads of the body or of COMMIT
  that differ.

**Each other mark is judged separately**, unit by unit: it is **set** only if
both reads are set, **clear** only if both read erased, and otherwise
**torn**. A difference in SEAL or in a BUSY unit between the two reads never
makes a slot invalid. This matters because those marks are programmed onto a
record that is already complete: a write cut during A1 leaves a torn strike
on what may be the only record, and a torn unit may read differently each
time (F4). Comparing the whole slot would turn that record invalid, which is
`Corrupt` after one cut, or lets E1 erase it.

A valid slot is **sealed** if SEAL is set. It is **busy** if any unit of any
BUSY pair is not clear (set or torn), and **proven busy** if some pair has its
strike unit set and its ack unit not clear. The ack is programmed only after the strike was
read back, so a proven-busy record has a completed strike, which reads set for
ever (F3). Blank never means empty: an empty record is a valid slot with length 0.

**Generation and position are locked.** A record of generation `g` lives only
in slot `g mod N`. So two valid slots never share a generation, by
construction; there is no "same generation, different content" case to
adjudicate. The generation is a `u64`; one that would pass the maximum is
refused (`Full`), never wrapped.

**Complete.** A record is *complete* when its COMMIT was programmed, synced
and verified in the run that wrote it. By F3 a complete record reads valid on
every read until its block is erased. The store's whole safety argument is
about never erasing the last complete record.

#### 6.4.3 The two erase rules

Every erase the store issues falls under exactly one of these.

- **E1, before a commit.** A slot may be erased only if it read **blank or
  invalid** in this run's scan (or was erased by this run and not programmed
  since). A slot that read valid or unreadable is never erased under E1,
  whatever its generation and however stale it looks. The forced reset of
  6.4.6 is the single, stated exception.
- **E2, after a commit.** Once this run has programmed, synced and verified a
  new record's COMMIT, it erases **every other slot, however it reads**, except
  the fallback when `keep_fallback` is true.

An erase means: `erase`, `sync`, `blank_check` of the whole slot. A failure is
retried twice (three attempts, 6.3), then reported. A slot's erase may be
skipped only when this handle erased and blank-verified it earlier in this run
and has not programmed it since (the **known-blank set**, held in memory,
empty at open). A slot is never programmed unless it is in that set: reading
as erased is not enough.

#### 6.4.4 Attempt: the one procedure that changes the store

Write, scrub and reset are all this procedure. Inputs: the **source** (a valid
slot, generation `g_s`), a payload, the scan of this run, and `keep`.

| Step | Action | On failure |
|---|---|---|
| A0 | Refuse `Full` if the payload exceeds the slot capacity or no generation is left. Choose the **target**: a slot other than the source that E1 allows; prefer one that read invalid, then blank, in slot order after the source. If there is none: **blocked**. Target generation: the smallest `g` above every valid generation seen with `g mod N ==` target index. | nothing was touched |
| A1 | Unless the source reads proven busy, or this run already completed a pair on it: take the first BUSY pair whose two units both read clear; program its strike unit, sync, read back; then its ack unit, sync, read back. If no pair reads clear: **blocked**. | nothing else was touched: `Failed` |
| A2 | Erase the target (E1), unless it is known-blank. | fail-A |
| A3 | Program the body. `sync`. Read back twice from the medium, not from a cache; both must equal the data. | fail-A |
| A4 | Program COMMIT. `sync`. Read back twice. **This is the commit point.** | fail-A |
| A5 | E2: erase every slot except the target and, if `keep`, the source. Slots holding a higher generation than the target first, then the rest. | fail-B |
| A6 | Program SEAL on the target, sync, read back. | fail-B |

**fail-A (the commit failed).** Erase the **target and no other slot**. Then
read the source again from the medium and check that it is valid, has the same
generation and CRC as before, and that no slot reads valid with a higher
generation. If all of that holds: `Failed(cause)`, and **the previous record
stays current**. If the erase fails or the check does not hold: `Unknown`. The
store never reports "rolled back" on the strength of the failure alone; the
new slot might read valid later, and only its verified erase rules that out.

**fail-B (after the commit).** The new record is current and is never erased.
Report `Committed { sealed: false }`; the next open repairs it (6.4.5). With
`keep` false this means **an older record may still be at rest**, and the
caller is told so.

Any error from a flash call, `Timeout` included, is a failure of that step with
the slot left as F4 or F5 describe; no later step of the table runs.
`Disconnected` ends the handle: the caller gets `Unknown`, and the next open
decides.

**The handle after an attempt.** After a commit (A4) the handle replaces its
scan: the target is the top, the erased slots are blank, the fallback is as
kept. It never reuses the scan it opened with. After `Unknown`, or after
`sealed: false`, the handle **refuses every write** (`Closed`) until the store
is opened again: its picture of the other slots is no longer known to be true.

**Why a pair, and why it is not trusted on sight.** A clean reading (6.4.5)
is true only if BUSY reads busy for ever once another slot was touched. A
strike cut while being programmed may read set now and clear later, so a run
may rely on BUSY only if a strike is known complete: because this run
completed it, or because an ack is present, which no run programs before
reading its strike back. Cuts that fall after the pair is complete, during the
long erases, use up no further pair: the next run finds the record proven
busy. Only a cut inside the two short programs of a pair uses one up.

#### 6.4.5 Open and recover

1. **Scan.** Read every slot as in 6.4.2. The known-blank set is empty.
2. **No valid slot.** Every slot blank: `Unformatted`. Any slot unreadable:
   `Unknown` (a failed read is not evidence of corruption, and `Corrupt`
   invites a format). Otherwise: `Corrupt`. Nothing is erased or programmed in
   any of the three.
3. **Top.** `H` is the valid slot with the highest generation.
4. **Clean.** If `H` is sealed, not busy, and every other slot is blank
   (or, with `keep_fallback`, at most one other slot is valid, with a lower
   generation, and the rest are blank): return `Current(H, Clean)`. A clean
   open issues **no program and no erase**.
5. **Recover.** Otherwise run the attempt of 6.4.4 with source `H`, payload
   that of `H`, and the store's own `keep_fallback`. This is the **scrub**: it
   rewrites the top record into another slot, one generation step up, then
   erases the rest (E2) and seals. A scrub always writes the **doubt** flag
   set; only a caller's write or reset writes it clear.
   - Completed through A6: `Current(new, recovered: true)`.
   - fail-B where every slot left unerased read **valid with a lower
     generation** in the scan: `Current(new, recovered: true, sealed: false)`.
   - fail-B with an unerased slot that read blank, invalid or unreadable in the
     scan: `Unknown` (it may hold a higher generation that reads valid later).
   - fail-A: try the next target E1 allows, each once. None left: `Unknown`.
   - blocked: `Unknown`. Nothing was erased.
6. Open **returns a record only from a clean state or after a commit made in
   this run**. It never returns the top of a state it could not repair,
   because another slot might outrank it at the next open.

7. **`recovered`.** The report says `recovered: true` if this open ran a scrub
   **or the current record carries the doubt flag**. So the fact that a record
   came out of a recovery survives power cuts until its caller next writes: an
   adapter that must act on a recovery (6.4.11) cannot miss it by losing power
   after the scrub sealed.

`Unknown` from open means: the store will not say which record is current. A
later open may succeed; a format or reset is the caller's decision.

There is one generation rule: an attempt, whether write, scrub or reset, takes
the smallest generation above the highest valid one that fits the target slot
(a step of 1 to `N - 1`). Earlier drafts stepped a scrub by two to keep a
torn slot from matching a later one; the position lock makes that unnecessary.

#### 6.4.6 Write, reset, format and forced reset

- **Write(payload)** needs a `Current` from this open and a handle that is not
  closed (6.4.4). It is the attempt with the current record as source and the
  doubt flag clear. Result: `Committed { sealed }`, `Full`, `Failed(cause)`,
  `Closed` or `Unknown`. `Committed { sealed: true }` is returned only after
  A6, so with `keep_fallback` false the previous record has by then been
  erased and verified blank.
- **Reset of a healthy store** (one that opens `Current`) is a write of the
  empty payload with `keep` forced to false: empty at the next generation,
  then every other slot erased, the fallback included. After `Committed
  { sealed: true }` no earlier record is at rest. A cut leaves the old record
  or the empty one; repeat the reset.
- **Format** applies only when **no slot reads valid** (`Unformatted` or
  `Corrupt`), including at the factory; for the counter region and the
  replay-ceiling store see re-provisioning in 6.4.11. It erases every slot in order, each verified
  blank, then writes the empty record at generation 1 in slot `1 mod N` (A3,
  A4), then SEAL. A torn format reads `Unformatted` if nothing was programmed,
  `Corrupt` if the generation 1 record is incomplete, or `Current(empty)` once
  COMMIT reads set. One more case exists: a slot not yet erased may read valid
  at a later open (F5), and then the store opens with that record or answers
  `Unknown`. In every case the caller repeats: format on `Unformatted` or
  `Corrupt`, reset on `Current`, forced reset on `Unknown`.
- **Forced reset** is for a store that stays `Unknown` (recovery blocked,
  6.4.9) when its owner asks for a wipe. It is never a format: erasing in slot
  order can remove the top first, and a cut then leaves an older record to be
  scrubbed and returned. Instead:
  1. Scan. If no slot reads valid: format.
  2. The source is the top `H`. Complete a BUSY pair on it if one reads clear.
     If none does, go on without: the reset is then **pairless**, and `H`
     carries no mark of this attempt.
  3. The target is a slot E1 allows; if there is none, the **valid slot with
     the lowest generation** other than `H`. This is the one place a slot that
     reads valid is erased before a commit.
  4. A2 to A6 with the empty payload, a generation above every valid one, and
     `keep` false.

  Until it completes, an open returns the record last returned, a record whose
  write was in flight, or the empty record, and may change among those; it
  never returns a record older than those, because the slot erased in step 3
  has the lowest generation and everything left outranks it. A cut can also
  leave `Corrupt` or `Unformatted` (the erased slot may have been the only
  complete one): then format.

  **Until it completes, `sealed: true` at an open proves nothing about what is
  at rest.** In a pairless reset a cut in step 3 or 4 leaves a part-erased
  slot, or the reset's own unfinished record, behind a source that has no mark
  of the attempt. The source's torn BUSY units may then read clear (F4) and
  the damaged slot blank (F5), and the open answers `Current` with `recovered:
  false, sealed: true`. No mark prevents this: the source can take none (F2)
  and no reading of a torn unit is stable. What still holds: the slot behind
  that answer is garbage that cannot read as a record (F7), the reset's own
  empty record, or what is left of the lowest-generation record; and an open
  that reads it as anything but blank scrubs.

  So **the owner of a forced reset holds the request until a write returns
  `Committed { sealed: true }`**, and until then repeats whatever the store
  answers: reset on `Current` (whatever `sealed` and `recovered` say; if the
  handle is closed, open again first), format on `Unformatted` or `Corrupt`,
  forced reset on `Unknown`. The owner bounds these attempts per request; a
  store that never reaches `Committed { sealed: true }` is reported as not
  wiped, never as done, and the request is kept. E2 of that write erases
  every other slot however it reads, so its seal is true: the store then
  holds the empty record and nothing else. An owner that lost the request in
  the cut has a store that was not wiped and may show the old record; that
  is the state before the request, and the request is made again.

  **Caller requirement.** Before it calls forced reset, the owner records the
  request where a power cut cannot lose it (not in this store) and clears the
  record only after a write returns `Committed { sealed: true }`. The store
  keeps no trace of the request that survives every cut, and cannot tell an
  unfinished wipe from a healthy store. An owner with no such place must not
  report the wipe done before that answer, and must tell whoever asked that
  after a power cut the request has to be made again.

  The `credential-store` crate provides this owner's loop as `wipe::wipe`
  (bounded attempts, `NotWiped` otherwise). The durable record of the request
  stays with the caller.

  It is not offered to the counter region or the replay-ceiling store
  (6.4.11).
- **Format is not cut-safe on a store with a valid slot.** A healthy store is
  reset; a blocked one is force-reset; neither is formatted.

#### 6.4.7 The `keep_fallback` policy

| | `keep_fallback = false` | `keep_fallback = true` |
|---|---|---|
| after `Committed { sealed: true }` | exactly one record exists; every other slot is verified blank | the new record and the one it replaced exist; every other slot is blank |
| a replaced secret | never at rest after a sealed commit | at rest until the write after next |
| top slot later unreadable or rotten (media fault) | `Corrupt` (or `Unknown`): the record is lost, never replaced by an older one | the fallback becomes the source; the store reopens `recovered: true` with a record **one write old** |
| minimum slots | 3 (current, target, one spare) | 4 (current, fallback, target, one spare) |
| intended for | configuration: a superseded passphrase must not stay or return | counters and attempt counts: losing the record is worse than seeing one a step old |

The fallback is always the **source** of the top record, never "the second
highest generation": a half-written higher record is not a fallback. It is
kept as it is. No rule reads it as a second copy, verifies it or repairs it
while a higher valid slot exists; the scan reads it on the same terms as any
slot (6.4.2), and it becomes the source only when it is the highest valid
slot.

- After a caller's sealed write, with no media fault, the source was a
  record returned from a clean state or from the handle's own commit: the
  fallback is a complete copy of the record replaced.
- After a scrub the fallback holds the same payload as the top, but it is
  the slot the recovery started from, damage included: its COMMIT may be
  torn, or it may be part erased and only reading valid (F4, F5). It may
  read invalid at any later open. That open is not clean and scrubs from
  the top, which leaves a complete fallback. If the top is lost while the
  fallback reads invalid, the answer is `Corrupt` or `Unknown`, never an
  older record.
- So "one write old" is promised from the caller's first sealed write after
  an open, not from a `recovered: true` open alone. A caller that depends
  on the fallback writes once after `recovered: true`. Both profiles that
  keep one already do (6.4.11): the attempt count commits `count + 1`, the
  counter region commits its raises.

The spare slot is what keeps recovery from blocking. With one spare, blocking
needs two slots left by cuts that both read valid without being complete;
with none it needs one. Blocking is safe (nothing is erased) but returns
`Unknown` until a read changes or the store is reset.

A caller with `keep_fallback = true` must treat `recovered: true` as "possibly
one write behind" (6.4.11).

#### 6.4.8 Outcomes

```rust
pub enum Opened<'a> {
    Current { record: &'a [u8], report: Report },   // may be empty (length 0)
    Unformatted,   // every slot blank; never treated as empty
    Corrupt,       // every slot read, none valid, not all blank
    Unknown,       // the store does not say which record is current
}
pub struct Report {
    pub recovered: bool, // this open scrubbed, or the record carries the doubt flag
    pub sealed: bool,
}
pub enum Written { Committed { sealed: bool } }
pub enum WriteError {
    Full,              // payload too long or generation exhausted; nothing touched
    Failed(FlashError),// the previous record stays current (verified by read-back)
    Unknown,           // either record may be current at the next open
    Closed,            // the handle saw Unknown or sealed: false; reopen first
}
```

| Outcome | The previous record stays current? |
|---|---|
| `Full` | yes; no flash operation was issued |
| `Failed` | yes; the target was erased and the source re-read |
| `Closed` | yes; no flash operation was issued |
| `Committed { sealed: false }` | no, the new one is current; an older record may still be at rest; the handle is closed |
| `Unknown` | not stated; old or new, fixed by the next successful open |
| power cut | old or new, fixed by the next successful open |

No error or `Debug` text carries payload bytes (section 2, rule 8).

#### 6.4.9 Why it holds: every cut point

Take a clean store: top `C` (complete, sealed, payload `P_old`), an optional
fallback, every other slot reliably blank. A write of `P_new` starts. The
table lists every place a cut can fall, what flash holds, and what later opens
can return. `T` is the target.

| Cut | Flash afterwards | Later opens |
|---|---|---|
| before A1 | unchanged | clean, `P_old` |
| during A1 | `C` has a torn strike or ack; nothing else touched | BUSY reads clear: clean, true, `P_old`. Reads busy: scrub, `P_old`; unless it reads proven busy, that scrub completes a pair of its own first |
| A1 done, before or during A2 | `C` proven busy for good; `T` as it was, garbage, or part erased | `C` is top and busy: scrub, `P_old`, using no further pair |
| during A3 | `T` holds a torn body, COMMIT clear | `T` can never read valid: scrub from `C`, `P_old` |
| A3 done, before A4 | `T` body complete, COMMIT clear | as above |
| during A4 | `T` has a torn COMMIT over a complete body | `T` reads valid: it is top, scrub copies `P_new`. `T` reads invalid: scrub from `C`, `P_old`, and E2 erases `T` |
| A4 done, before A5 | `C` and `T` both complete | `T` is top: scrub, `P_new` |
| during A5 | `T` complete; other slots part erased | `T` reads valid always and outranks them: scrub, `P_new` |
| A5 done, during A6 | `T` complete, others blank, SEAL torn | SEAL reads set: clean, true, `P_new`. Otherwise scrub, `P_new` |
| after A6 | clean | `P_new` |

A scrub is the same procedure with the same cut points, so the argument
repeats for cuts during recovery, to any depth. What carries it is five facts.

1. **A complete record always exists** (after one completed format). E1 never
   erases a slot that reads valid, and a complete record always reads valid
   (F3), so only E2 erases complete records, and E2 runs only after this run
   made a new complete one, which it does not erase. This excludes the
   **scrub that destroys both records**, including after a weak write with
   `keep_fallback` true: the surviving record is never the target. `Corrupt`
   and `Unformatted` therefore cannot arise from cuts alone, and neither can
   "same generation, different content" (position lock).
2. **Everything that can read valid carries `P_old` or `P_new`.** Every
   record above `C` was written by an attempt that copied the then-highest
   valid record or carried the write's payload. A valid read is a complete
   body (COMMIT rule) or what an interrupted erase left of one (F5, F7). The
   fallback's older payload is never the top: `C`, or a complete record above
   it, always reads valid.
3. **A clean reading is true.** If the top reads sealed, not busy, with the
   other slots as expected, then SEAL was begun, so its E2 completed; no
   attempt ran from it since, or a strike would have been complete before that
   attempt touched anything, and would read busy for ever (a pair cut while
   being programmed touched nothing else; an attempt goes on only when it
   completed a pair itself or found an ack, never because BUSY merely reads
   set); and a sealed record that E2 later
   began to erase lies below a complete record, so it is not the top. So every
   other slot is reliably blank, and nothing can appear later. This excludes
   **ghost slots**: a slot that read blank or invalid at one open cannot turn
   into a record at a later one, because a store with such a slot never reads
   clean, and recovery erases every other slot however it reads before it
   seals.
   The one exception is an unfinished forced reset (6.4.6): a pairless one runs
   an attempt from a source it could not mark, so from its start until its
   `Committed { sealed: true }` a clean reading is not evidence about the other
   slots.
4. **Open returns only from a clean state or from a commit of its own run.**
   So once any open or write has returned payload `P`, every later open
   returns `P` until the next write. The outcome of an interrupted write is
   old or new, decided once, never revised.
5. **A failed commit is not reported as rolled back unless the target was
   erased and verified blank and the source re-read.** A completed erase is
   reliable (F1), so the failed record cannot return at a higher generation:
   this excludes the **failed sync or read-back** case. If the erase cannot be
   completed the outcome is `Unknown`, which claims nothing.

**Superseded configuration** (`keep_fallback` false). After `Committed {
sealed: true }`, the old record's slot was erased and verified blank in this
run; after a `Current` report with `sealed: true`, in the run that
programmed SEAL. Either way it is not at rest and cannot become current,
whatever later happens to the new slot. (An unfinished forced reset is the
exception, 6.4.6: there only the write's own `Committed { sealed: true }`
counts.) Between A4 and the end of A5 the old record still exists; a cut
there leaves it at rest until the next open, which erases it. In that window
the write has not returned.

**A torn format** is covered in 6.4.6: the reader sees `Unformatted`,
`Corrupt`, or a record, and repeats the step.

**What cuts can still cost.** Recovery can block, in two ways, and then the
store returns `Unknown` and erases nothing.

- Every slot other than the top reads valid, so E1 allows no target. This
  needs as many cuts inside the short COMMIT program, or at the very start of
  an erase, as there are spare slots, each leaving a slot that reads valid.
- No BUSY pair on the source reads clear and the source does not read proven
  busy. This needs `B` cuts, each inside the two short programs of a pair,
  on one source record. A restart loop that cuts during the erases (the usual
  brown-out) does not get there: after the first pair the record is proven
  busy and no further pair is used.

A store blocked for good is recovered by a forced reset (6.4.6). The counter
region and the replay-ceiling store cannot be reset; 6.4.11 says what happens
to them.

#### 6.4.10 Media faults

These break F1 to F7, so the store detects and reports; it cannot exclude.

| Fault | Handling |
|---|---|
| bit flip or stuck bit in a complete record | the slot reads invalid. `keep_fallback` true: the fallback is recovered, one write old, `recovered: true`. False: `Corrupt` |
| a weak write (verified, later reads differently) | as a bit flip. The double read-back at A3 and A4 and the double read at scan narrow it, not close it |
| `ReadFailed` on a slot | unreadable: never the top, never an E1 target, erased only by E2. Never treated as blank |
| erase fails on a target | fail-A; the next target is tried; then `Failed` or `Unknown` |
| erase fails in E2 | `sealed: false`; the next open scrubs again, one rewrite per open while the block is bad. Reported as worn storage |
| program or sync fails | fail-A before the commit point; `sealed: false` after it |
| top unreadable, older slot valid | with `keep_fallback` true the older slot is recovered and reported `recovered: true`; the caller applies 6.4.11. With false no older slot exists after a sealed commit |

**What is still promised under a media fault**, and what is not:

- A write reported `Failed` never becomes current (its target was erased and
  verified).
- With `keep_fallback` false, no record older than the last one returned
  **with `sealed: true`**, by an open or by a write, becomes current. An
  answer with `sealed: false` sets no such floor: a slot its E2 could not
  erase may hold an older record, and if the new slot is then lost that
  record is current again. A caller acts on a new record as final only after
  a sealed answer (6.4.11 does). With `keep_fallback` true, at most the
  record one write older than the last sealed answer becomes current, and
  the open that returns it reports `recovered: true`, at that open and at
  every later one until the caller writes. An unfinished forced reset is the
  exception (6.4.6): a `sealed: true` answer from an open during it sets no
  floor, and if the top is then lost, the remains of the record erased in
  step 3 can become current. The floor holds again from the reset's
  `Committed { sealed: true }`.
- **Not promised:** that the answer never changes. If the new top is lost
  while an old top is only part erased, that old record can read clean (F5
  lets its marks read either way), be returned, and later give way to a slot
  that read blank. Media faults combined with cuts can therefore produce the
  change that cuts alone cannot. Callers that cannot tolerate it use the
  rules of 6.4.11.

#### 6.4.11 Profiles: attempt counts, the counter region, the replay ceiling

The store guarantees that a power cut never lowers a record that only grows:
a write of a larger value leaves old or new, decided once (6.4.9). A lost slot
is a different matter (6.4.10): with a fallback, the survivor is one write old.
The profiles below make that safe. Each is policy over the same store.

**Attempt counts** (`keep_fallback = true`; PRV00's attempts store).

1. If open reports `recovered: true`, the adapter writes `count + 1` and
   reports the store open only after `Committed { sealed: true }`. If that
   write does not commit, the store is not open and handshakes are refused.
2. Because the doubt flag is in the record, a power cut between the scrub and
   that write does not lose the obligation: the next open reports
   `recovered: true` again.
3. So a lost newest record never lowers a count. The survivor is one write
   old: one too low if the lost write was a charge, and then the `+ 1`
   restores it; too high if the lost write was the reset to zero, which only
   errs towards refusing.

**The counter region** (802.15.4 frame counters and anything else where a
reused value breaks a cipher: the nonce is key, extended address and counter).
`keep_fallback = true`. The record is a **ceiling** `S`: every value below
`S` may have been used.

1. **`R` is the counter service's block size**, fixed for the life of the
   region. Every write raises the record by exactly `R`. The adapter refuses
   to write a value below the record or more than `R` above it.
2. **Every open raises, whatever the report says.** Once per open, and not
   on each later load of the counter, the adapter commits `S + R` (the
   raise) and then `S + 2R` (the reserve). Values from `S + R` up to
   `S + 2R` are used only after the second `Committed { sealed: true }`.
   Values from `S` to `S + R` are skipped.
   On the counter service's interface this is: **at the first load after
   open the adapter commits `S + R` and returns it; the service's first
   `compare_and_store` is the `S + 2R` reserve.** The service's block size
   equals `R`. Later loads in the same open return the record as it stands
   and commit nothing. That is the same two writes of `R`, in the same
   order, as above; the service uses no value until its
   `compare_and_store` returns committed and sealed.
3. **Two writes, not one.** A single write of `S + 2R` would leave a fallback
   two blocks behind the top; lose the top after issuing from that block and
   the next open's raise lands inside values already issued. With steps of
   `R` the fallback is never more than `R` behind, which the raise covers.
4. **Reserve-ahead.** To go further the adapter commits one more `R` and
   uses the new values only after `Committed { sealed: true }`. On `Failed`,
   `Unknown`, `Closed`, `Full` or `sealed: false` it uses none of them and
   reopens.
5. **Why the raise cannot depend on the report alone.** Suppose it did. The
   top `S` is lost; open recovers the fallback `S - R`, scrubs and seals it;
   power fails before the adapter's raise. The next open is clean. Without
   the doubt flag it reports nothing, the adapter commits `S` and issues
   from `S - R`: values already used. The store's doubt flag closes this
   (the second open reports `recovered: true`), and the unconditional raise
   closes it again without relying on the flag. Both are required: either
   one alone passes the model of 6.4.15, and a cipher is not the place for
   one line of defence.
6. `Unformatted`, `Corrupt`, `Unknown` and an empty record give **no counter
   at all**. An empty record yields no counter until the region is provisioned:
   provisioning, under the rule below, writes the first ceiling, the one write
   that is not a raise by `R`.

The region itself:

- A store under the counter-region profile runs in its **own sub-region**, an attenuated handle
  (section 9) covering only its slots. Only the counter adapter holds it.
- **Factory reset, physical reset and forced reset are never given that
  handle.** No reset path lowers, empties or formats the counter store. A new
  key does not reset it; the counter keeps climbing across keys.
- **Format is applied at first provisioning. It is applied again only with a
  new extended address, or after the operator attests that every key this
  address sent under is replaced.** The same holds for a counter that is
  `Full` (it would pass the frame counter's maximum): the adapter stops, and
  only a new address or that attestation starts it again.
- **`Unformatted` does not prove the address never sent.** A chip erase or a
  reflash gives the same state as a new device. So the first format needs the
  same attestation, or a new address. The store cannot supply that evidence
  and does not claim to.
- **The region can stop for good.** `Corrupt` (two slots lost), or recovery
  blocked for ever (6.4.9: every other slot left reading valid, or `B` cuts
  inside BUSY pairs on one record), leaves it answering no counter, and
  nothing in the field may format it. The device then sends no secured frame
  until an operator provisions the region again under the rule above. To
  make this rare the region uses at least five slots (two spares) and gives
  BUSY every spare unit of each slot. This is a stated cost: stopping is the
  safe failure for a nonce.
- Wear: two commits per open and one per `R` values. `R` is chosen so that
  the device's lifetime of frames and restarts stays inside `N` times the
  rated endurance (6.4.12).

**Re-provisioning** (the counter region and the replay-ceiling store). The
operation that the rules above call "provisioning again" is this, and nothing
else:

- It is done with a tool outside the field firmware. For the counter region,
  only after a new extended address is assigned or the operator has attested
  that every key this address sent under is replaced.
- For the replay-ceiling store, re-provisioning requires the operator's
  attestation that every key under which this device accepted a secured frame,
  including the link keys that protect key transport, is replaced; a new extended
  address alone is not enough. The tool removes those keys before it erases the
  region, and the retirement records are lost with it, so the old keys, and any
  link key that could deliver them again, must not be installed again.
- The tool **erases the whole region, verifies it blank, then formats**
  (6.4.6), then makes the first provisioning write (the first ceiling, or the
  first table). A cut at any point is handled by repeating it from the erase.
- **No firmware reset path holds this operation**, and the field firmware
  never formats these regions itself.
- **No counter and no delivery is given until the format and the first
  provisioning write have both committed.** An empty record, `Unformatted`,
  `Corrupt` and `Unknown` all mean: not provisioned.
- Firmware that starts between two runs of the tool may still find an old
  record that the erase has not reached. It treats it as any other open: the
  raise of rule 2 applies, so nothing already issued is issued again. For the
  replay-ceiling store this is safe only because the keys were removed before
  the erase (above).

**The replay-ceiling store** (for each sender, the highest frame counter
accepted, so that an old frame is never accepted again).

- **One store holds the whole table as one record**: an entry per sender, key
  identifier and key check value, each a ceiling, and the retirement records. A write replaces the table; every write carries every entry
  that is not being retired.
- `keep_fallback = false`: an older table must never come back, so none is
  kept. **Losing the record stops secured delivery from every sender**
  (`Corrupt`), until the store is re-provisioned.
- Its own sub-region, withheld from every reset path, like the counter region,
  and re-provisioned only under the stricter rule of re-provisioning above.
- **"Never decreases" applies per entry.** The adapter refuses a write that
  lowers any entry, or that drops an entry other than by retirement.
- **An entry is removed only by the retirement write**, and that write is
  committed (`Committed { sealed: true }`) **before the entry's ceiling is
  dropped from memory** and before the sender's key is discarded. Until then
  the adapter goes on refusing frames at or below the ceiling.
- A sender with no entry is refused. The replay check never accepts it. The only
  way to an entry is admission, and all of these hold: (a) the frame
  authenticates under a key that is accepted and not retired; (b) no retirement
  record in the same record covers that key; (c) where the protocol has a
  freshness exchange, it has succeeded, and the entry starts at the proven
  counter; otherwise the entry starts at the frame's counter; (d) the table has
  room (and, for a neighbor-scoped key, so does the neighbor table); (e) the
  table with the new entry and every other entry returned
  `Committed { sealed: true }` before anything from the sender is delivered. A
  full table refuses. The caller's policy decides when an entry may be created;
  it never creates one for a retired key. Keys are identified by a one-way check
  value of the key itself, not by a sequence number that wraps; a window and its
  entry are identified by sender, key identifier and that key's check value, so
  installing a key whose check value is already recorded reuses its entries, also
  after leave, factory reset and rejoin. Retirement is always of a whole key: one
  write removes all its entries and adds its retirement record, so neither exists
  without the other. No entry is removed while its key is accepted, not even for
  a removed peer. A protocol layer that bounds the retired list states what it
  gives up. Without a freshness exchange, a device with no entry accepts any
  captured frames of that sender replayed in rising counter order, each once,
  until the genuine sender's counter passes them.
- **A frame is delivered only after the table whose entry covers it returned
  `Committed { sealed: true }`.** `sealed: false` means an older table may
  still be on flash; if the new slot were then lost, the older one would be
  recovered and frames already delivered would be accepted again. So after
  `sealed: false`, `Failed`, `Unknown` or `Closed` nothing is delivered and
  the store is reopened.
- Ceilings are reserved ahead in blocks like the counter, so that a write
  is not needed per frame; after any open, frames at or below a stored
  ceiling are refused, including ones that were never received. That loses
  frames after a restart and never accepts one twice.

None of the three protects against restoring an older image of the region;
that needs a platform rollback counter and is reported `not-live` without one.

#### 6.4.12 Wear and read disturb

- A clean open issues no program and no erase, so restarts alone do not wear
  the store.
- A write issues at most `N` erases: the target, then every other slot. Within
  one run the known-blank set removes the repeats, and the steady cost is
  **one erase per write** (the slot the old record leaves), rotating over all
  slots, so each block sees about one erase per `N` writes. The first write
  after an open pays up to `N`.
- Each BUSY pair is two small programs and no erase. A slot's pairs are
  renewed when the slot is next erased.
- Each interrupted or failed write costs one scrub at the next open: at most
  one extra rewrite and `N` erases. It is paid per interruption, not per open,
  except while a block cannot be erased (6.4.10).
- Expected life is about `N` times `endurance` writes in the steady case and
  `endurance` writes when every run does a single write. A caller that writes
  on a timer bounds its rate; `endurance == 0` (unknown) is reported, not
  assumed generous.
- Every retry erases first (6.3); nothing is reprogrammed in place.
- Reads do not wear, but repeated reads can disturb neighbouring cells on some
  flash. The store reads each slot twice at open and reads back what it
  writes; it does no background reading. A record that must survive years of
  restarts may be refreshed by an explicit scrub on a schedule its caller
  sets; the store does not refresh by itself.
- The erase time of 6.3 applies: an open that recovers can take `N` erases, so
  a radio stack opens its stores before it holds a deadline.

#### 6.4.13 Properties

Each is a test with a `cfg(test)` mutant that must make it fail. These are the
store's properties; section 13 does not repeat them.

| Id | Property | Mutant it must kill |
|---|---|---|
| RS-P1 | a slot is programmed only if this run erased it and verified it blank | a blank reading is trusted |
| RS-P2 | after any number of cuts, a formatted store never opens `Corrupt` or `Unformatted` | a valid-reading slot is used as target when no other is free |
| RS-P3 | outside E2 no slot that read valid or unreadable is erased | older slots erased before the new COMMIT is verified |
| RS-P4 | after a cut at any step, the next successful open returns the old or the new record, and every later open returns the same one | open returns the top of an unrepaired state |
| RS-P5 | a clean open implies every other slot is reliably blank (bar the fallback, and an unfinished forced reset, RS-P41) | BUSY not programmed before the target is touched; a BUSY that merely reads busy is trusted without an ack; SEAL programmed before E2 finishes |
| RS-P6 | a slot that read blank or invalid at one open never supplies the current record at a later one without a commit between | E2 skips slots that read blank |
| RS-P7 | no two valid slots share a generation; a record whose generation does not match its slot is invalid | position check removed |
| RS-P8 | a slot with a torn body is never valid | COMMIT programmed in the same call as the body |
| RS-P9 | `Committed` is returned only after two read-backs from the medium matched body and COMMIT | verify skipped, or served from a cache |
| RS-P10 | after a failed commit the result is `Failed` only if the target was erased, verified blank and the source re-read; otherwise `Unknown` | failure reported as rolled back without the erase or the read |
| RS-P11 | a failed commit erases the target and no other slot | failure path erases the source or the fallback |
| RS-P12 | with `keep_fallback` false, after a sealed commit or sealed open, no byte of an earlier record is at rest (an unfinished forced reset excepted, RS-P41) | the second-newest slot is kept |
| RS-P13 | with `keep_fallback` false, an earlier record never becomes current after a sealed commit, even if the new slot is then corrupted. An unfinished forced reset is the exception (6.4.6): a `sealed: true` answer from an open during it sets no floor, and if the top is then lost, the remains of the record erased in step 3 can become current. The floor holds again from the reset's `Committed { sealed: true }` | recovery falls back to a lower generation left on flash |
| RS-P14 | with `keep_fallback` true, the kept slot is the source of the top. After a caller's sealed write with no media fault it is a complete copy of the record replaced, and losing the top yields it, reported `recovered: true`. After a scrub it may be the damaged source: it is not promised to read valid, and if it does not the answer is `Corrupt` or `Unknown` | fallback chosen as second-highest generation, or the older fallback kept instead of the source; `recovered` not set |
| RS-P15 | blank is never empty; `Unformatted`, `Corrupt` and `Unknown` are never read as a record | all-blank read as empty |
| RS-P16 | a failed read never makes a slot blank, an E1 target, or the store `Corrupt` | `ReadFailed` mapped to invalid |
| RS-P17 | blocked recovery erases and programs nothing and returns `Unknown` | blocked recovery erases the lowest generation |
| RS-P18 | a format cut at any step reads `Unformatted`, `Corrupt`, `Unknown` or a record, and repeating the caller's step completes it; format is refused while a slot reads valid | empty record written before the erases |
| RS-P19 | a reset cut at any step leaves the old record or the empty one, and after it completes no earlier record is at rest | reset keeps the fallback |
| RS-P20 | a clean open issues no program and no erase; a write issues at most `N` erases | scrub on every open |
| RS-P21 | no generation wraps; exhaustion is `Full` with the previous record current | wrapping add |
| RS-P22 | a counter adapter never uses a value at or above a ceiling that was not `Committed { sealed: true }` | value used before the reserve write returns |
| RS-P23 | across any cuts, restarts and lost records, no counter value is issued twice | the raise skipped when the report is clean, so a rolled-back record is used as is |
| RS-P24 | no reset, forced reset or format path can reach the counter region or the replay-ceiling store | factory reset given the counter handle |
| RS-P25 | `Unformatted`, `Corrupt`, `Unknown` or an empty record in the counter region yields no counter | blank region or empty record started at zero |
| RS-P26 | the raise is committed once per open, not on each load of the counter | raise inside load |
| RS-P27 | every counter write raises the record by exactly `R`; a lower value or a larger step is refused | `R` larger than the block; raise and reserve merged into one write of `2R` |
| RS-P28 | a scrub writes the doubt flag, only a caller's write clears it, and an open whose record carries it reports `recovered: true` | scrub copies the flag as it found it |
| RS-P29 | an attempts adapter that sees `recovered: true` commits `count + 1` before it reports the store open | the `+ 1` deferred to the next handshake |
| RS-P30 | for every sender, the ceiling returned by any open, and the one held in memory, is never below one under which a frame of that sender was delivered | frames delivered after `sealed: false` |
| RS-P31 | `sealed: true` is reported only if every E2 erase verified blank | SEAL programmed after a failed erase |
| RS-P32 | after `Unknown` or `sealed: false` the handle refuses writes; after a commit it uses the new scan | the opening scan reused for a second write |
| RS-P33 | a cut after a BUSY pair is complete uses up no further pair, for any number of such cuts | ack unit not written, so every attempt takes a new pair |
| RS-P34 | a forced reset never yields a record older than the top it started from; once a write of it returns `Committed { sealed: true }` the empty record is alone at rest | the blocked store is formatted in slot order |
| RS-P41 | between the start of a forced reset and that sealed write, an open's `sealed: true` is not taken as proof of what is at rest: the owner repeats (reset, format or forced reset by answer), and no slot behind such an answer can read as a record older than the top other than the remains of the one erased in step 3 | the owner stops at the first `Current` with `sealed: true` |
| RS-P42 | the floor "never an older record" is set only by an answer with `sealed: true`; after `sealed: false` the record returned before it may return. An unfinished forced reset is the exception (6.4.6): a `sealed: true` answer from an open during it sets no floor, and if the top is then lost, the remains of the record erased in step 3 can become current. The floor holds again from the reset's `Committed { sealed: true }` | an unsealed answer taken as the floor |
| RS-P35 | a slot whose CRC does not match, or whose COMMIT is not exactly set, is never valid; a SEAL that is not exactly set is not sealed (F7) | CRC not checked; a mark accepted when merely not clear |
| RS-P36 | an error, `Timeout` or `Disconnected` from any flash call stops the procedure at that step | the error ignored and the next step issued |
| RS-P37 | a SEAL or BUSY unit that reads differently on the two reads never makes a slot invalid, unreadable or an E1 target | the two reads compared over the whole slot |
| RS-P38 | a replay entry leaves the table only by a committed retirement write, and its ceiling is enforced until that write has committed | a raise for one sender writes the table without the others; the ceiling dropped from memory before the retirement commits |
| RS-P39 | a sender with no entry is refused, and gets one only by admission | an absent entry treated as a new sender with ceiling zero; admitted under a retired key; delivers before the admission commits; entry removed without a retirement record in the same write; reinstall gets a fresh generation or check value |
| RS-P40 | no counter and no delivery is given from an empty record, or before the format and the first provisioning write have both committed; no firmware path formats these regions | an empty record started at zero; the firmware formats on `Unformatted` |

RS-P2, P4, P5, P6, P10, P18, P23, P30, P33, P34, P37, P38 and P40 **are to be
checked exhaustively** in the implementing crate, over a model flash that
follows F1 to F7: every cut point of every step, every reading F4 and F5 allow
at each open, both policies, to a stated depth of cuts and faults. The model
flash must let a torn mark read differently on each read, on the two reads of
one scan as well as between opens, and the search must include writes made
after an open that recovered, not only after a clean one. 6.4.15 says what a
drafting model has and has not covered so far. The slot decoder is to be
fuzzed. The rest are property tests over seeded operation and fault
sequences.

#### 6.4.14 Faults

Each row is tested for handling while the fault lasts and recovery after it
clears; a scripted fault that never fires fails the test. These are the store's
faults; section 12 does not repeat them.

| Id | Inject | Expected handling | Expected recovery |
|---|---|---|---|
| RS-F1 | power cut before, during and after each of A1 to A6 of a write | old or new record, as the table in 6.4.9; never neither, never a mix | the next uncut open returns one of them, sealed; later opens agree |
| RS-F2 | power cut at every step of the scrub that follows RS-F1, repeated to the stated depth | a complete record always remains; nothing valid is erased before a new COMMIT | an uncut open completes |
| RS-F3 | power cut at every erase and program of a format | `Unformatted`, `Corrupt`, or a record | format or reset repeated: empty generation 1 or empty at the next generation |
| RS-F4 | power cut at every step of a reset | old record or empty; no older record returns | reset repeated completes; nothing earlier at rest |
| RS-F5 | a cut slot that reads invalid or blank at one open and valid at the next (torn COMMIT; part-erased old record) | the first open erases it in E2 before sealing, or does not return a record | later opens return the same record as the first |
| RS-F6 | cuts that leave every other slot reading valid | blocked: `Unknown`, no erase, no program | a changed reading, or a reset, restores service |
| RS-F7 | single and double bit flips, and a burst, in the body, the CRC and each mark of the top | slot invalid or not clean; fallback recovered and `recovered: true`, or `Corrupt` | reset or format, then writes work; with a fallback, the scrub leaves a sealed store |
| RS-F8 | stuck bit in the target so that erase never verifies blank | three attempts, then the next target; none left: `Failed`, previous record current | a healthy slot or region works |
| RS-F9 | erase failure during E2 | `sealed: false`, new record current, older record reported as possibly at rest | when the block erases, the next open seals |
| RS-F10 | program failure, `sync` failure and read-back mismatch at A3 and at A4 | target erased, source re-read, `Failed`; the new record never appears later | the next write succeeds |
| RS-F11 | RS-F10 with the target's erase failing too, or the source failing its re-read | `Unknown`; no claim | the next open returns old or new and keeps to it |
| RS-F12 | `ReadFailed` on one slot at open: the top; a non-top slot; all slots | unreadable, not blank; never an E1 target; no valid slot and one unreadable gives `Unknown`, not `Corrupt` | reads restored: the store opens |
| RS-F13 | a weak new record: verifies, then reads invalid at a later open, with a cut at each scrub step | with a fallback: the fallback survives every cut and is recovered. Without: `Corrupt`, never an older record | reset or format; with a fallback, a sealed store |
| RS-F14 | a stale read cache during verify | verify reads the medium and fails the write | cache cleared: write succeeds |
| RS-F15 | `Timeout` or `Disconnected` during each flash call | step failure as F4 or F5; `Unknown` on a lost handle | reopen decides |
| RS-F16 | payload over capacity; generation at the maximum | `Full` before any flash operation | a smaller payload writes; exhaustion needs a format |
| RS-F17 | counter region: newest slot unreadable, stale older slot valid | store reports `recovered: true`; adapter raises by `R` and reserves by `R` as at every open; no value reused | counting continues above every value ever issued |
| RS-F18 | counter region: chip erase or reflash (all blank) | `Unformatted`; no counter; no automatic format | a new extended address, or the operator's attestation that every key is replaced, then provisioning |
| RS-F19 | counter region: power cut between reserving in memory and `Committed`, at every step | no value at or above the old ceiling was used; old or new ceiling after restart | restart reserves again; no reuse |
| RS-F20 | counter region and replay-ceiling store: factory reset, physical reset and forced reset of the device | both stores untouched; the reset code holds no handle to them | counter continues; ceiling holds |
| RS-F21 | restart loop: every open cut during its target erase, for more opens than `B` | the record stays proven busy; no further BUSY pair is used; a complete record always remains | the first uncut open recovers and seals |
| RS-F22 | `B` cuts, each inside a BUSY pair program, on one source | blocked: `Unknown`, nothing erased | forced reset; for the counter region, operator provisioning |
| RS-F23 | forced reset of a blocked store, cut at every step | last record, in-flight record, empty, `Corrupt` or `Unformatted`; never an older record | repeated: empty alone at rest |
| RS-F24 | counter region: newest record lost, the open that recovers the older one is cut after the scrub seals and before the raise | the next open raises regardless of its report, and reports `recovered: true` from the doubt flag; no value reused | counting continues above every value issued |
| RS-F25 | counter region: newest record lost twice in a row; lost during the raise; lost during the reserve | each open raises by `R` and reserves by `R`; no value reused | as RS-F24 |
| RS-F26 | replay-ceiling store: an E2 erase fails (`sealed: false`), then the new slot is lost | nothing was delivered under the unsealed ceiling; the older ceiling returns and is still at or above every delivered frame | reopen seals; delivery resumes |
| RS-F27 | a write after `Unknown` or `sealed: false` without reopening | `Closed`; no flash operation | reopen, then write |
| RS-F28 | attempts store: newest record lost, power cut between the scrub and the `+ 1` | next open reports `recovered: true`; `+ 1` committed before the store is reported open | count never below the charged value |
| RS-F29 | a flickering mark on the only record: a write cut during A1 (torn strike or ack), or a SEAL cut during A6, so that the unit reads differently on the two reads of a scan | the slot is valid; the mark is torn; never `Corrupt`, never erased under E1 | the next uncut open scrubs and seals |
| RS-F30 | re-provisioning tool cut at every erase, format and provisioning step; field firmware started after each cut | no counter and no delivery from an empty, blank or corrupt region; an old record not yet erased is opened under rule 2, nothing reissued | the tool repeated from the erase completes; numbering starts from the provisioned ceiling |
| RS-F31 | replay table: retirement write cut at every step, or failed; a raise for one sender cut at every step | every other entry unchanged or raised, never lowered or dropped; the retired sender is either still held to its ceiling or refused | reopen; retirement repeated |
| RS-F32 | replay table: the record lost | `Corrupt`: no secured delivery from any sender | re-provisioning, only after attested replacement of every key, key-transport link keys included, removed before the erase; a new extended address is not enough |
| RS-F33 | forced reset with every BUSY pair of the source torn; cut during the erase of step 3; the torn units then read clear and the part-erased slot blank | `Current(old record, recovered: false, sealed: true)` over a slot that is not reliably blank; never an older record | the owner repeats: reset, `Committed { sealed: true }`, empty record alone at rest |
| RS-F34 | `keep_fallback` true: recovery from a top with a torn COMMIT or from a part-erased record; the kept source later reads invalid, alone or together with the loss of the top | not clean, scrub from the top; with the top lost, `Corrupt` or `Unknown`; never an older record | the scrub leaves a complete fallback; after `Corrupt`, format |

#### 6.4.15 What this does not claim

- Nothing here is implemented or run on hardware. F1 to F7 are assumptions to
  confirm from each chip's documentation.
- **A drafting model, and its limits.** A small explicit-state model of this
  section was explored while drafting. It is evidence about the rule as
  modelled, not about any implementation, and the checked model belongs in the
  implementing crate's tests
  ([#23388](https://github.com/adhithyan15/coding-adventures/issues/23388)). What it covered, with every reading F4 and F5
  allow at each open:
  - write, reset, scrub and forced reset, including writes after an open that
    recovered: three slots without a fallback and four with one; up to 4 cuts,
    6 opens, 2 writes (and 3 cuts, 6 opens, 4 writes with a fallback), no media
    fault; BUSY limited to 2 pairs; torn marks read either way at every open;
  - the same with media faults (a lost record, a failed program at A3 or A4,
    a failed erase after it), reset included: 3 cuts with 1 fault and 2 cuts
    with 2, over 5 opens and 2 writes. Failed commits are explored only in
    these runs, since a failed commit is a media fault;
  - format from an all-blank and an all-garbage region: up to 4 cuts, 7 opens;
  - a restart loop of 40 opens, each cut after BUSY was complete and before
    COMMIT, the cut point cycling through target part erased, erased, body
    torn and body complete. This follows four paths and is not a state search
    (13 distinct states): at each open it checks that every reading recovers,
    that a complete record remains and that no further BUSY pair is used;
  - the counter adapter, four slots, issued values tracked, one reserve-ahead
    write beyond the start: 2 cuts with 2 lost records, and 3 cuts with 1,
    over 5 opens;
  - re-provisioning: the tool cut at every step, field firmware started after
    each cut (with one further cut and 3 opens), then counting from the
    provisioned ceiling;
  - the replay table, two senders, three slots, raises and one retirement:
    3 cuts with no fault, 2 cuts with 1 fault over 5 opens, and 2 cuts with 2
    faults over 4 opens.
  - the gap runs, added with RS-P41 and RS-P42: forced reset without a pair,
    a write or a scrub whose E2 erase fails, and the kept fallback: three
    slots without a fallback and four with one; 4 cuts, 6 opens, 2 writes
    with one BUSY pair and 3 cuts, 5 opens with two, no fault; 3 cuts with 1
    fault and 2 cuts with 2, over 5 opens with one pair.

  It found no violation of RS-P2, P4, P5, P6, P10, P18, P23, P30, P33, P34,
  P37, P38 or P40 within those bounds, and each of these mutants was caught:
  the two reads compared over the whole slot; BUSY omitted; BUSY trusted
  without an ack; no ack unit; SEAL not required; E2 skipped; older slots
  erased first; a valid slot used as target; open returning an unrepaired
  top; a stale scan reused; a failed commit not erased; a blocked store
  formatted in slot order; the empty record written before a format's
  erases; the raise skipped on a clean report (the earlier text of 6.4.11);
  raise and reserve merged into one write; a step of `2R`; a raise per load;
  an empty record started at zero; delivery after `sealed: false`; SEAL
  after a failed erase; a raise that drops the other senders' entries; a
  ceiling dropped before its retirement commits; an absent sender treated as
  new; an owner that takes a sealed open for a finished wipe
  (`wipe_trusts_sealed`); an unsealed answer taken as the floor
  (`unsealed_is_floor`); the older fallback kept instead of the source
  (`keep_old_fallback`). It also showed that under a media fault combined
  with cuts the answer can change between opens (6.4.10), which is why that
  is not promised; for the replay table the same combination can make an
  interrupted retirement take effect late, which the "no entry, refused"
  rule makes safe.
- **What the gap runs check.** Forced reset without a pair: the model
  reaches sealed answers over a part-erased slot (counted), checks that no
  such slot can read as an older record, and runs the owner's repeat to the
  sealed empty record. An unsealed answer, from a write or from an open's
  scrub, leaves the floor at the last sealed answer. After a caller's write
  with no media fault the fallback is the complete record replaced; after a
  scrub, and after writes under media faults, a weaker fallback is counted,
  not forbidden.
- **Not covered by that model:** more cuts, opens, writes or slots than
  stated; more than 2 BUSY pairs; a mark that differs between the two reads
  of one scan as a separate event (the model has one reading of each mark
  per open, which may differ from the next open; the whole-slot mutant
  stands for the two-read case); unreadable slots (`ReadFailed`); bit flips
  and stuck bits as such (a lost record is modelled as a slot that can no
  longer read valid); a weak write as distinct from a lost record; an erase
  that fails on a target or during recovery at open; `sync` failures;
  `Timeout` and `Disconnected`; media faults while a run is in progress,
  other than one failed program or one failed erase per write; media faults
  in the format, restart-loop and re-provisioning runs; the known-blank set
  across many writes of one run; generation exhaustion; the byte layout, CRC
  and mark decoding (F7 is assumed, not exercised); the attempts adapter
  (only its pattern, a raise on `recovered`, was run); more than one
  reserve-ahead write, or more than two senders; creating a replay entry;
  the operator's attestation, which the model takes as given once the
  provisioning write commits; more than one counter or table store at once;
  how an owner keeps a forced-reset request across a cut (a caller
  requirement, 6.4.6). RS-P31, P32 and P39 are covered only by one mutant
  each (for P39 the absent-sender one; admission is not modelled). RS-P1,
  P3, P7 to P9, P11 to P13, P15 to P17, P19 to P22, P24 to P29, P35 and P36
  have no model evidence at all.
- The integrity check does not resist tampering, and the store does not
  detect an older image of the region being restored.
- Liveness is not unconditional: blocked recovery (6.4.9) and a block that
  cannot be erased both leave the store answering `Unknown` or unsealed until
  a forced reset or a repair, and the counter region can stop for good
  (6.4.11).

### 6.5 Other layers over the port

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
  therefore not slept through. `wait` clears the wake flag atomically as it
  returns.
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
  from join authority. Receive-only and narrowed radio wrappers refuse
  `set_pending` and `set_pending_all`. A wrapper never widens and gives no
  access to what it wraps.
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
it clears. A scripted fault that never fires fails the test. The record store's
faults are RS-F1 to RS-F34 (6.4.14).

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
| CP-R7 | pending bit wrong: clear with data waiting (child sleeps), or set with nothing waiting (child stays awake); table full; table lost on reset; a forged data poll; a forged acknowledgement | clear: `acked_pending` seen, data kept to its persistence deadline, then reported undelivered; set: the child's wait is bounded and it sleeps; full or new epoch: bit set for all; forged poll: the table is unchanged and, where security is required, nothing is released, releases stay rate-limited; forged ACK: not taken as proof of delivery | table rewritten: the next poll gets the right bit, data is delivered, the child sleeps again; the real child's verified poll is served |
| CP-F1 | out-of-range, unaligned, overflowing offsets; write-protected | refused before hardware | a valid call works |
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
| CP-P14 | `now` never decreases across wraps | high word read once |
| CP-P15 | an alarm never fires early | deadline rounded down |
| CP-P16 | `fill` is complete or `out` is all zero | returns a partial buffer |
| CP-P17 | a health failure latches | cleared by the next good sample |
| CP-P18 | attenuated handles cannot exceed or recover the parent's scope | wrapper exposes the inner handle; narrowed radio still allows promiscuous filter |
| CP-P19 | errors and `Debug` text hold no payload, address, SSID or secret | derived `Debug` |
| CP-P20 | nothing touches a caller's buffer after return, and no old callback feeds a new epoch | DMA left running after `Timeout`; callback left registered |
| CP-P21 | an HCI packet is written whole with a matching length, or the epoch ends | writes before comparing lengths; continues after a partial write |
| CP-P22 | a completion event is never dropped | overflow drops the newest event whatever its kind |
| CP-P23 | `link_up` is true only after the negotiated security passed; nothing rejoins by itself | link raised before the check; auto-reconnect left on |
| CP-P24 | no output follows loss of the source's random mode or a failed test or reseed | mode checked only at open |
| CP-P25 | a wake raised before `wait` is not lost | flag cleared on entry to `wait` |
| CP-P26 | a blocked read on one split handle does not stall another | one lock held across a blocking read |
| CP-P27 | after `set_pending` returns `Ok`, and in a new epoch or with a full table, no source with data waiting is acknowledged with the bit clear | new epoch starts clear; full table silently drops an entry |
| CP-P28 | a forged poll releases nothing where security is required and never changes the pending table; `Acknowledged` alone is not delivery | held data released on an unverified poll; an acknowledgement taken as delivery |

CP-P4, P13 and P14 are candidates for exhaustive or proved checks; the
rest are property tests. The record store's properties are RS-P1 to RS-P42
(6.4.13). Fuzz the H4 framer, the slot decoder and each port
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
   and reports blank as `Unformatted`. PRV00 section 10 cites section 6.4 and
   adds only policy.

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
