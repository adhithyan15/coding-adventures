# USB06 — usb-hcd-fake

Parent: [PRN00](PRN00-composable-print-stack.md). Implements the
`UsbHostController` trait of [USB05](USB05-usb-host-stack.md).

Status: **build** (wave J, milestone 4).

## Purpose and layer

A host controller made of software, below seam B. Where
[`usb-host-fake`](USB03-usb-host-fake-and-printer-class.md) fails a whole
transfer, this fake models **transactions** (one packet and its handshake), so
the faults that live at that level, the ones real boards see, can be produced on
demand and reproduced exactly.

`std`, `#![forbid(unsafe_code)]`. Dependencies: `usb-host-stack`,
`usb-host-core`, `usb-host-fake` (for `ScriptedDevice` and `DeviceBehaviour`, so
one simulated printer serves both seams), `fault-plan`, `mono-clock`.
Capabilities: none.

```rust
pub struct FakeHcd { .. }
impl FakeHcd {
    pub fn new(ports: u8, clock: SimClock, faults: FaultPlan<HcdOp, HcdEffect>) -> Self;
    pub fn control(&self) -> FakeHcdControl;    // plug, unplug, inspect bus log
}
impl FakeHcdControl {
    pub fn plug(&self, port: PortId, device: ScriptedDevice, speed: Speed);
    pub fn unplug(&self, port: PortId);
    pub fn log(&self) -> Vec<BusRecord>;        // bounded; token, address, endpoint, toggle, handshake
    pub fn open_pipes(&self) -> usize;
}
impl UsbHostController for FakeHcd { .. }
```

## The model

- Each simulated device has a bus state (default, addressed, configured), an
  address, per-endpoint halt flags and a **device-side data toggle**. The fake
  answers standard requests (`GET_DESCRIPTOR`, `SET_ADDRESS`,
  `SET_CONFIGURATION`, `SET_INTERFACE`, `CLEAR_FEATURE`) from the descriptors;
  class and vendor requests go to `DeviceBehaviour`.
- Each pipe has a **host-side toggle**. A transfer is split into packets of the
  pipe's max size. An IN packet whose toggle is not the expected one is a
  retransmission and is discarded, as real controllers do, so a forgotten
  `reset_toggle` shows up as missing data.
- A device ignores traffic for an address it does not have. Two devices at
  address 0 answering together is recorded as a bus violation and fails the
  test.
- Time: each transaction, NAK and reset advances the `SimClock`.

## Faults

```rust
pub enum HcdOp { PortEvent, Reset, Setup, DataIn, DataOut, Status }
pub enum HcdEffect {
    Nak { count: u32 },          // a storm; u32::MAX never ends
    Stall,
    Babble,
    NoResponse,                  // timeout after three attempts
    BadCrc { times: u8 },        // 1..=2 recovers, 3 is Protocol
    LostHandshake,               // data accepted, ACK lost: device resends the same toggle
    ToggleError,                 // device uses the wrong DATA0/DATA1
    Disconnect,                  // unplug mid-transfer
    Short { max: usize },
    ZeroLength,
    Corrupt { offset: usize, mask: u8 },   // damage that passes CRC (bad device firmware)
    ResetFails,
    Bounce { times: u8 },        // connect/disconnect chatter
    Overcurrent,
}
```

Faults are keyed per transaction, so "the third DATA packet of the second bulk
transfer" is expressible with `queue_after`.

## Evidence

| ID | Property | Mutant it kills |
|---|---|---|
| HF-P1 | with no faults, bytes out equal bytes received for any sizes and max packet | loses the final short packet |
| HF-P2 | an exact multiple of max packet is delivered without requiring an extra packet on a bounded read | waits for a zero-length packet |
| HF-P3 | `LostHandshake` never duplicates data on either side | ignores the repeated toggle |
| HF-P4 | each effect surfaces as its documented `HcdError`, with `transferred_at_least` not above what the device received | counts the failed packet |
| HF-P5 | the same plan and seed give the same bus log | unseeded ordering |
| HF-P6 | every `Nak` storm ends at the timeout | loop bounded by NAK count only |

- E4 fuzz (semantic / black-box-uninstrumented): operation and fault sequences
  through the trait, 20,000 cases; no panic, log bounded to 4096 records.
- Hostile: port out of range, stale `PipeId`, max packet 0, zero-length
  buffers, unplug during every transaction index of a full enumeration.
- SAT/Warrant: the toggle rule for one endpoint as a two-bit state machine
  (no data lost or duplicated under one lost handshake). Fallback
  `proved-over-model`; the rest `not-yet-provable`.
- This is a fake, not a USB conformance model: it makes no electrical or timing
  claim, and passing against it is host software evidence only.
- Coverage 95%.
