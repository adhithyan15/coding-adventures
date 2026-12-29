# USB02 — usb-host-linux

Parent: [PRN00](PRN00-composable-print-stack.md). Implements
[USB00](USB00-usb-host-core.md).

Status: **build** (wave J, after milestone 1); **not hardware-verified**. Part B
is specified only.

## Part A — usbfs backend (seam A)

### Purpose and layer

USB through usbfs (`/dev/bus/usb/BBB/DDD`), the kernel's raw per-device files,
on Linux including small single-board computers. `std`,
`target_os = "linux"` only. Dependencies: `usb-host-core`, `libc`
(allow-listed). Errors are `usb-host-core`'s.

```rust
pub struct LinuxUsbHost<S: Usbfs = SystemUsbfs> { .. }
impl LinuxUsbHost<SystemUsbfs> { pub fn system() -> Self; }
impl<S: Usbfs> LinuxUsbHost<S> { pub fn with_usbfs(fs: S) -> Self; }
impl<S: Usbfs> UsbHost for LinuxUsbHost<S> { type Device = LinuxUsbDevice<S>; .. }
pub fn error_from_errno(errno: i32) -> UsbError;
```

### The seam

```rust
pub trait Usbfs {
    fn list(&self) -> Result<Vec<NodeName>, i32>;            // (bus, device), at most 512
    fn open(&self, node: NodeName) -> Result<i32, i32>;       // fd or errno
    fn read(&self, fd: i32, buf: &mut [u8]) -> Result<usize, i32>;
    /// # Safety: `arg` points to the struct that `request` expects.
    unsafe fn ioctl(&self, fd: i32, request: u64, arg: *mut c_void) -> Result<i32, i32>;
    fn close(&self, fd: i32);
}
```

All struct building, pointer passing and length handling is above the seam, so
`cargo miri test` runs it against a fake that reads and writes through `arg`.
`SystemUsbfs` (`cfg(not(miri))`) is the only caller of `libc`. File descriptors
are owned by an RAII wrapper.

### ioctls

Structs are `#[repr(C)]` mirrors of `linux/usbdevice_fs.h`; request numbers are
computed with the `_IO/_IOR/_IOWR('U', nr, type)` formula from `size_of`, so
32-bit and 64-bit builds both match. A test checks the numbers against the
header. The generic `_IOC` layout (arm, x86) and a little-endian target are
assumed; other targets are a compile error.

| Name | nr | direction | argument |
|---|---|---|---|
| CONTROL | 0 | RW | `{u8 bRequestType, u8 bRequest, u16 wValue, u16 wIndex, u16 wLength, u32 timeout_ms, void* data}` |
| BULK | 2 | RW | `{uint ep, uint len, uint timeout_ms, void* data}` |
| SETINTERFACE | 4 | R | `{uint interface, uint altsetting}` |
| CLAIMINTERFACE | 15 | R | `uint` |
| RELEASEINTERFACE | 16 | R | `uint` |
| IOCTL | 18 | RW | `{int ifno, int ioctl_code, void* data}` (wraps CONNECT) |
| RESET | 20 | none | |
| CLEAR_HALT | 21 | R | `uint` endpoint |
| CONNECT | 23 | none | via IOCTL |
| DISCONNECT_CLAIM | 27 | R | `{uint interface, uint flags, char driver[256]}` |

| USB00 | usbfs |
|---|---|
| `devices` | list the bus directories; read each node (device then configuration descriptors, at most 18 + 4096 bytes); unreadable nodes are skipped |
| `poll_event` | relist and feed `DeviceTracker` (a kernel uevent socket is a later refinement) |
| serial | `GET_DESCRIPTOR(string)` control request into `SerialNumber`; `None` on failure |
| `open` | open read/write |
| `claim_interface` | `DISCONNECT_CLAIM` with flags that detach only the printer driver (`usblp`); any other holder is `Busy`. Then `SETINTERFACE` if non-zero |
| release / drop | `RELEASEINTERFACE`, then reconnect the kernel driver if we detached one |
| `bulk_out` | `BULK` in chunks of at most 16 KiB; a short result counts toward `transferred_at_least` and is an error |
| `bulk_in` | `BULK`; a result of 0 is `Ok(0)` |
| `interrupt_in` / `interrupt_out` | `BULK` on the interrupt endpoint (the kernel issues an interrupt transfer) |
| `clear_halt` | `CLEAR_HALT` |

The USB00 buffer-multiple and overrun-recovery rules apply. A timed-out `BULK`
does not report how much moved, so writes report only earlier chunks, and
`EINTR` is not retried. `DeviceId` and `location` encode bus and device numbers,
which change on re-enumeration, so `location` is not a stable port position
here.

### Error mapping

| errno | `UsbError` |
|---|---|
| `EPIPE` | `Stall` |
| `ETIMEDOUT` | `Timeout` |
| `ENODEV`, `ESHUTDOWN`, `ENOENT` | `Disconnected` (`ENOENT` at `open`: `NotFound`) |
| `EBUSY` | `Busy` |
| `EACCES`, `EPERM` | `AccessDenied` |
| `EOVERFLOW` | `Overflow` |
| `EPROTO`, `EILSEQ` | `Protocol` |
| `EINVAL` | `InvalidArgument` |
| `ENOTTY`, `ENOSYS` | `Unsupported` |
| other | `Os(errno)` |

`AccessDenied` messages suggest a udev rule for the device's vendor id; the
crate never changes permissions.

### Capabilities and build

```json
"capabilities": [
  {"category": "fs", "action": "list", "target": "/dev/bus/usb/*", "justification": "Enumerate USB device nodes."},
  {"category": "fs", "action": "read", "target": "/dev/bus/usb/*", "justification": "Read descriptors."},
  {"category": "fs", "action": "write", "target": "/dev/bus/usb/*", "justification": "Claim interfaces and transfer."},
  {"category": "ffi", "action": "call", "target": "libc", "justification": "open, read, ioctl, close."}],
"banned_construct_exceptions": [
  {"construct": "unsafe_code", "language": "rust", "justification": "usbfs ioctls, confined to the seam and the transfer module."}]
```

`BUILD_linux` runs the full gate with a 95% coverage target (the `SystemUsbfs`
forwarding file is excluded and listed as uncovered in the README).

### Evidence

| ID | Property | Mutant it kills |
|---|---|---|
| UL-P1 | every errno maps to an error | `_ => Ok` |
| UL-P2 | no ioctl carries a zero timeout | truncating conversion |
| UL-P3 | chunked writes preserve order and count completed bytes only | counts a failed chunk |
| UL-P4 | every fd is closed and every claim released once, driver reattached if detached | missing release on error path |
| UL-P5 | a returned length above the buffer is an error | trusts the ioctl result |
| UL-P6 | an interface held by a driver other than `usblp` is never detached | unconditional disconnect |

- E4 fuzz (semantic / black-box-uninstrumented): fake node contents and ioctl
  results, 50,000 cases.
- Hostile: short descriptor reads, 65535-byte lengths, negative and oversized
  results, 1000 nodes.
- Fake: an in-memory `Usbfs`; injects any errno per ioctl, short transfers,
  nodes vanishing between list and open.
- Miri: as USB01. Proofs: ioctl number packing and errno table, fallback
  `proved-over-model`; ioctl code `not-yet-provable`.

## Part B — the `/dev/usb/lp*` route (specified only)

The in-box `usblp` driver already claims class-7 devices and offers a byte
device, `/dev/usb/lpN`. Using it is not a seam-A backend (there are no
descriptors or endpoints to see); it is a **link-level** backend: a `ByteLink`
([DIO00](DIO00-fault-plan-and-device-link.md)) plus discovery.

| Need | Route |
|---|---|
| write / read | `write`, non-blocking `read` with `poll` against the caller's `Wait` |
| device id | the driver's get-device-id ioctl (same 2-byte-length format as USB03) |
| port status | `LPGETSTATUS` (same three bits) |
| identity (vendor, product) | the driver's vid/pid ioctl or sysfs |

`LinkProperties`: `delivery = Buffered` (a successful write proves only that the
kernel took the bytes), direction from whether the file opens for reading.
Progress after a failed write is `AtLeast`. It needs no driver detach and only
group permission on the node, so it is the gentler choice where it works; its
cost is weaker progress information and no access to other interfaces. The
ioctl numbers and read semantics are to be taken from the kernel source and
checked on hardware when built; nothing here is verified. A future crate would
declare `fs read/write /dev/usb/lp*` and `ffi call libc`.
