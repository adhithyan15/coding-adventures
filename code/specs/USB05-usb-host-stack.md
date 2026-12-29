# USB05 — usb-host-stack and the host-controller trait

Parent: [PRN00](PRN00-composable-print-stack.md). Implements
[USB00](USB00-usb-host-core.md) (seam A) on top of seam B, defined here. Fake:
[USB06](USB06-usb-hcd-fake.md). Real controllers:
[USB07](USB07-usb-hcd-bare-metal.md).

Status: **build** (wave J, after milestone 1; delivers milestone 4: the
simulated printer enumerated by our own stack).

## What this is, for a newcomer

A USB cable does nothing by itself. Something on the host side has to notice
that a device was plugged in, wake it, give it a number, ask what it is and tell
it to start. A desktop OS does all of that invisibly. On a bare microcontroller
nobody does, so this crate does. It is the part of "a USB driver stack" that is
the same for every chip. The part that differs per chip, actually putting
packets on the wire, sits behind one trait, the **host controller** (HCD).

## Crate

`usb-host-stack`: `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`.
Dependencies: `usb-host-core`, `mono-clock`
([DIO01](DIO01-mono-clock.md)). Capabilities: none (the controller, clock and
pacer are injected).

## Seam B: `UsbHostController`

```rust
pub struct PortId(pub u8);
pub struct PipeId(pub u16);
pub enum Speed { Low, Full, High }
pub struct PipeSpec { pub address: u8, pub endpoint: EndpointAddress,
    pub transfer: TransferType, pub max_packet_size: u16, pub speed: Speed, pub interval: u8 }
pub enum ControlData<'a> { None, In(&'a mut [u8]), Out(&'a [u8]) }

pub enum HcdEvent {
    Connected { port: PortId, speed: Speed },
    Disconnected { port: PortId },
    ResetDone { port: PortId, speed: Speed },   // speed may be refined by reset
    Overcurrent { port: PortId },
}

pub trait UsbHostController {
    fn port_count(&self) -> u8;
    fn poll_event(&mut self) -> Option<HcdEvent>;                 // never blocks
    fn reset_port(&mut self, port: PortId) -> Result<(), HcdError>; // starts reset; completes with ResetDone
    fn open_pipe(&mut self, spec: PipeSpec) -> Result<PipeId, HcdError>;
    fn close_pipe(&mut self, pipe: PipeId);
    fn control(&mut self, pipe: PipeId, setup: [u8; 8], data: ControlData<'_>, timeout: Duration) -> Result<usize, HcdError>;
    fn transfer_in(&mut self, pipe: PipeId, buf: &mut [u8], timeout: Duration) -> Result<usize, HcdError>;
    fn transfer_out(&mut self, pipe: PipeId, data: &[u8], timeout: Duration) -> Result<(), HcdOutError>;
    fn reset_toggle(&mut self, pipe: PipeId);                      // host side back to DATA0
}

pub enum HcdError { Disconnected, Stall, Timeout, Babble, Protocol, DataToggle,
    NoResources, InvalidPipe, Unsupported, Controller(u32) }
pub struct HcdOutError { pub error: HcdError, pub transferred_at_least: usize }
```

Division of labour:

| Controller (below the seam) | Stack (above it) |
|---|---|
| tokens, packets, CRC and handshakes | which request to send and when |
| data-toggle tracking per pipe | telling it to reset a toggle |
| NAK retry until the timeout | what a timeout means |
| frame and microframe timing, interrupt-pipe intervals | addresses, descriptors, configuration |
| port power and electrical reset signalling | the reset and recovery delays around it |

Contract: a STALL is returned at once; NAK is retried until the timeout;
`transfer_in` ends on a full buffer or a short packet, returns `Ok(0)` for a
zero-length packet, and on timeout returns `Ok(n)` if `n > 0` bytes arrived,
else `Timeout`. A control `Timeout` or `Protocol` is not retried by the
controller beyond the bus's own three attempts per transaction. `Babble` (a
device sent more than the packet or buffer allows) maps to `Overflow`.

A limit worth knowing: controllers that assign device addresses themselves and
manage rings in memory (xHCI) do not fit this trait. They are not a target; the
operating system already drives them on the machines that have them.

## The stack

```rust
pub struct Limits { pub max_devices: u8 /* 8 */, pub max_config_len: u16 /* 1024, at most 4096 */,
    pub enumeration_attempts: u8 /* 3 */ }
pub struct UsbStack<H: UsbHostController, C: MonoClock> { .. }
impl<H: UsbHostController, C: MonoClock> UsbStack<H, C> {
    pub fn new(controller: H, clock: C, limits: Limits) -> Self;
    pub fn service(&mut self);                  // advance port state machines without sleeping
}
impl<H, C> UsbHost for UsbStack<H, C> { type Device = StackDevice<H, C>; .. }  // poll_event calls service()
pub struct StackDevice<H, C> { .. }              // implements UsbDevice

pub enum EnumerationFailure { Reset, ShortDescriptor, BadMaxPacket, Address,
    Descriptor(DescriptorError), ConfigTooLong, Transfer(HcdError), TooManyDevices }
impl<H, C> UsbStack<H, C> { pub fn last_failure(&self, port: PortId) -> Option<&EnumerationFailure>; }
```

The stack and its devices share the controller through `Rc<RefCell<..>>`: single
threaded, no atomics needed, so it builds for small cores.

### Enumeration state machine

One machine per port. Waits are deadlines on the injected clock, checked by
`service`; nothing sleeps.

```text
 Empty
   | Connected
 Debounce (100 ms stable; any change restarts)
   |
 Resetting  -- reset_port, wait ResetDone
   |
 Recovery (10 ms)
   |
 ProbeMps     address 0, mps 8: GET_DESCRIPTOR(device) reading 8 bytes -> bMaxPacketSize0
   |
 SetAddress   SET_ADDRESS(n), wait 2 ms, close address-0 pipe, open pipe at n with real mps
   |
 Describe     18-byte device descriptor; 9-byte configuration header; wTotalLength bytes
   |
 Configure    SET_CONFIGURATION(value)
   |
 Ready        emit HostEvent::Attached
 any step fails -> retry from Resetting, at most `enumeration_attempts`
                -> Failed: emit AttachFailed, stay until Disconnected
 Disconnected in any state -> close pipes, free address, emit Detached if Ready -> Empty
```

Why the 8-byte read: before it, the host does not know how large the device's
control packets may be, and 8 is the one size every device accepts.
`bMaxPacketSize0` must be legal for the speed (low: 8; full: 8, 16, 32 or 64;
high: 64).

Only one port is in states `Resetting` to `SetAddress` at a time, because two
devices must never both answer address 0.

### Address table and ids

A fixed table maps addresses `1..=127` (bounded by `max_devices`) to port,
speed, descriptors and pipes. Addresses are handed out round-robin, so a freed
one is not reused at once. `DeviceId` is a `u64` counter and is **never**
reused. A `StackDevice` holds its id, not its address, so a stale handle gets
`Disconnected` even if the address has a new owner.

### Seam A on top

- `claim_interface` marks the interface, sends `SET_INTERFACE` if the alternate
  is non-zero and opens a pipe per endpoint; a second claim is `Busy`.
- `control_in/out` use the control pipe; `bulk_*` and `interrupt_*` use the
  endpoint pipe. The USB00 buffer rule is enforced here.
- **Clear-stall**: `clear_halt` sends `CLEAR_FEATURE(ENDPOINT_HALT)` and then
  `reset_toggle`. Both, in that order: the device resets its toggle to DATA0,
  and a host that does not follow silently loses the next packet. Toggles are
  also reset after `SET_CONFIGURATION` and `SET_INTERFACE`.
- A stalled control request needs no clear: the next SETUP clears it.
- `Overflow` follows USB00 rule 5.
- `reset` resets the port and re-enumerates; the old handle is `Disconnected`.
- `DeviceInfo.location` is the port number; the serial is read with
  `GET_DESCRIPTOR(string)` into `SerialNumber`, and string bytes are not kept.

### Hubs, later

A hub is detected (class 9) and reported as an ordinary device with no children.
Hub support will add a route (port path) to the address table, hub class
requests for port power and reset, the hub's status-change interrupt pipe, and
transaction translation parameters in `PipeSpec` for slow devices behind a
high-speed hub. Isochronous transfers and power management are also out.

## Evidence

| ID | Property | Mutant it kills |
|---|---|---|
| ST-P1 | for every valid simulated device, enumeration reaches `Ready` with descriptors equal to the device's | full descriptor read with the 8-byte length |
| ST-P2 | at most one device answers address 0 at any time | second port reset during `SetAddress` |
| ST-P3 | no two live devices share an address; ids never repeat | address freed but pipes left open |
| ST-P4 | after `clear_halt`, the next transfer's data arrives whole | `reset_toggle` omitted |
| ST-P5 | any fault sequence ends each port in `Ready`, `Failed` or `Empty` within a bounded number of `service` calls | unbounded retry |
| ST-P6 | every opened pipe is closed once its device goes | disconnect during enumeration leaks a pipe |
| ST-P7 | no configuration longer than the limit is allocated or read | trusts `wTotalLength` |
| ST-P8 | the same simulated printer gives the same byte stream through this stack as through `usb-host-fake` | chunking that drops the final short packet |

- E4 fuzz (semantic / black-box-uninstrumented): descriptor bytes returned
  during enumeration and fault or event sequences; 50,000 cases.
- Hostile: `bMaxPacketSize0` 0, 7 and 255; `wTotalLength` 0 and 65535;
  connect/disconnect bouncing; a device that stalls every request, NAKs forever
  or changes its descriptors between reads; 127 devices.
- SAT/Warrant: address allocation over a 128-bit set, max-packet validity by
  speed, the port state transition table (finite; candidate for a Warrant
  proof that no transition leaves two ports at address 0). Fallback
  `proved-over-model`; the async whole is `not-yet-provable`.
- Fake: [USB06](USB06-usb-hcd-fake.md).
- Coverage 95%. A bare-metal target compile is reported separately from host
  tests ([BVM14](BVM14-board-port-contract-and-qualification.md) gates); none
  implies hardware support.
