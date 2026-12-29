# USB01 — usb-host-macos

Parent: [PRN00](PRN00-composable-print-stack.md). Implements
[USB00](USB00-usb-host-core.md).

Status: **build** (wave C, milestone 1).

## Purpose and layer

The first real seam-A backend: Apple's `IOUSBLib` reached through this
repository's own `extern "C"` declarations. No third-party crates, no bindgen.

## Choosing the API

macOS offers two user-space routes. Both were probed against a real printer:

| | `IOUSBLib` (chosen) | `IOUSBHost` (alternative) |
|---|---|---|
| Shape | C "COM" objects: a pointer to a table of function pointers | Objective-C framework |
| From Rust | `extern "C"` + `#[repr(C)]` tables | through `objc-bridge`, with blocks and `NSError` |
| Exclusive claim by others | `0xe00002c5` (exclusive access), unambiguous | generic `0xe00002c9`, indistinguishable from other faults |
| Standing | older, still shipped and working | Apple's newer interface |

`IOUSBHost` is recorded as the fallback should Apple retire `IOUSBLib`; it
would be a second implementation behind the same traits.

No root, entitlement or permission prompt was needed for the printer. Other
processes' *device* user clients (browsers, games platforms) do not block an
*interface* claim.

## Crate

`usb-host-macos`: `std`; contents compiled for `target_os = "macos"` only (other
targets build an empty crate). Dependencies: `usb-host-core`. Unsafe code is
allowed only in the modules named below.

```rust
pub struct MacosUsbHost<K: IoKit = SystemIoKit> { .. }
impl MacosUsbHost<SystemIoKit> { pub fn system() -> Self; }
impl<K: IoKit> MacosUsbHost<K> { pub fn with_iokit(kit: K) -> Self; }
impl<K: IoKit> UsbHost for MacosUsbHost<K> { type Device = MacosUsbDevice<K>; .. }
pub fn error_from_ioreturn(code: i32) -> UsbError;
```

Only the program constructs `MacosUsbHost::system()`. Devices are not `Send`.
Errors are `usb-host-core`'s; this crate defines no error type.

## One pinned interface version

An `IOUSBLib` object is obtained by UUID, and each UUID names one layout of the
function table. This crate asks for exactly:

| Object | UUID constant | Why |
|---|---|---|
| device | `kIOUSBDeviceInterfaceID187` | `GetConfigurationDescriptorPtr`, `USBDeviceReEnumerate` |
| interface | `kIOUSBInterfaceInterfaceID190` | has `ReadPipeTO`, `WritePipeTO` (added in 182) and `ClearPipeStallBothEnds` (added in 190) |

The probe used the oldest interface UUID, which has no timeout calls, so the
`...TO` paths are **not yet hardware-verified**. There is no fallback to another
version: if the query fails the result is `Unsupported`.

Layouts, slot order and UUID bytes come from the SDK headers, not from memory:
`$(xcrun --show-sdk-path)/System/Library/Frameworks/IOKit.framework/Headers/usb/{IOUSBLib.h,USB.h}`
and `.../Headers/IOCFPlugIn.h`. A test compares `offset_of` for every used slot
against constants recorded from those headers.

## The CFPlugIn dance

A registry entry (`io_service_t`) is not yet a usable object. Three steps turn
it into one:

```text
 io_service_t
   | IOCreatePlugInInterfaceForService(service, kIOUSBInterfaceUserClientTypeID,
   |                                   kIOCFPlugInInterfaceID, &plugin, &score)
 IOCFPlugInInterface **plugin
   | (*plugin)->QueryInterface(plugin, CFUUIDGetUUIDBytes(kIOUSBInterfaceInterfaceID190), &iface)
   | (*plugin)->Release(plugin)          always, success or not
 IOUSBInterfaceInterface190 **iface      then USBInterfaceOpen
```

The "interface" is a pointer to a pointer to a `#[repr(C)]` struct whose first
four slots are `_reserved`, `QueryInterface`, `AddRef`, `Release`.
`CFUUIDBytes` is sixteen bytes passed **by value**; the UUID constants are built
with `CFUUIDGetConstantUUIDWithBytes`.

## The Miri seam: at the C-call level

The seam must sit **below** the pointer code, or Miri checks nothing.

- `src/ffi.rs`: `#[repr(C)]` mirrors of `IOUSBDeviceInterface187`,
  `IOUSBInterfaceInterface190`, `IOCFPlugInInterface`, `IOUSBDevRequestTO`,
  and type aliases.
- `trait IoKit`: the free C functions only, with their raw signatures as
  `unsafe fn` (`IOServiceMatching`, `IOServiceGetMatchingServices`,
  `IOIteratorNext`, `IOObjectRelease`, `IORegistryEntryCreateCFProperty`,
  `IORegistryEntryGetRegistryEntryID`, `IOCreatePlugInInterfaceForService`,
  the CF dictionary, number, string and UUID functions used, `CFRelease`).
- `src/transfer.rs`, `src/device.rs`: every vtable dereference, out-pointer and
  length check, generic over `K`.
- `src/system.rs` (`#[cfg(not(miri))]`): `SystemIoKit` forwards to the `IOKit`
  and `CoreFoundation` frameworks and holds the only `#[link]` blocks.
- `tests/fake_iokit.rs`: `FakeIoKit` builds real tables out of Rust
  `extern "C" fn`s, writes through the out-pointers and returns scripted codes.
  It runs under `cargo miri test`.

Every `unsafe` block has a `// SAFETY:` comment. COM-style objects are owned by
RAII wrappers that call `Release` exactly once, `io_service_t` and iterators by
one calling `IOObjectRelease`, CF objects by one calling `CFRelease`.

## Operations

| USB00 | IOKit |
|---|---|
| `devices` | match `"IOUSBHostDevice"`; read the named properties `idVendor`, `idProduct`, device class fields, `locationID`, serial string; `DeviceId` = registry entry id |
| `poll_event` | scan as for `devices`, feed `DeviceTracker`. No notification port or run loop |
| `open` | device plug-in (`kIOUSBDeviceUserClientTypeID`); `USBDeviceOpen` is **not** called |
| configuration | `GetConfiguration` + `GetConfigurationDescriptorPtr`; copy `wTotalLength` bytes (capped at 4096) and parse |
| `claim_interface` | match `"IOUSBHostInterface"` by `idVendor`, `idProduct`, `bInterfaceNumber` and `locationID`; plug-in; `USBInterfaceOpen`; `SetAlternateInterface` if non-zero |
| pipes | `GetNumEndpoints` + `GetPipeProperties` (pipe refs start at 1) map endpoint address to pipe ref, type and max packet |
| control | `ControlRequestTO` on pipe 0 of a claimed interface, both timeouts set; report `wLenDone`. With no claimed interface: `NotClaimed` |
| `bulk_in` | `ReadPipeTO` (`size` is in/out) |
| `bulk_out` | `WritePipeTO` in chunks of at most 4096 |
| `interrupt_in` / `interrupt_out` | `Unsupported` in this version (see below) |
| `clear_halt` | `ClearPipeStallBothEnds` |
| `reset` | `Unsupported` unless `USBDeviceOpen` succeeds, then `ResetDevice` |

**Interrupt pipes.** The SDK header states that the timeout forms return
`kIOReturnBadArgument` on an interrupt pipe, so a bounded interrupt read needs
`ReadPipeAsync`, a completion callback, a run-loop source and `AbortPipe`. No
consumer in this effort needs it (the printer class is bulk only), so it is
specified and deferred; returning `Unsupported` is honest where blocking forever
is not.

`ReadPipeTO` and `WritePipeTO` take `noDataTimeout` and `completionTimeout` in
milliseconds where 0 means none; both get the caller's non-zero value. After a
timeout or stall the pipe may be left halted: call `ClearPipeStallBothEnds`
before returning the error, with no data retry.

## Observed behaviour (normative, from the probe)

| Observation | Required handling |
|---|---|
| full speed, bulk OUT `0x02` and IN `0x81`, 64-byte packets | discovered from descriptors, never hard-coded |
| read with nothing pending returns 0 bytes, success, immediately | `Ok(0)` |
| read buffer below 64 gives `0xe00002e8`; the reply is lost | rejected up front; if seen anyway, `Overflow` after clearing the pipe |
| the next read gives `0xe0005000` until the stall is cleared | `Stall` |
| second open while held gives `0xe00002c5` | `Busy` |
| a 16 KB write completed in about 42 ms; status packets arrive unsolicited up to 1.4 s later | nothing here assumes a reply follows a write |

## Error mapping

| `IOReturn` | value | `UsbError` |
|---|---|---|
| `kIOReturnNoDevice`, `kIOReturnNotAttached` | `e00002c0`, `e00002d9` | `Disconnected` |
| `kIOReturnNotResponding` | `e00002ed` | `Disconnected` |
| `kIOReturnExclusiveAccess`, `kIOReturnBusy` | `e00002c5`, `e00002d5` | `Busy` |
| `kIOReturnNotPrivileged`, `kIOReturnNotPermitted` | `e00002c1`, `e00002e2` | `AccessDenied` |
| `kIOUSBPipeStalled`, `kUSBHostReturnPipeStalled` | `e000404f`, `e0005000` | `Stall` |
| `kIOUSBTransactionTimeout`, `kIOReturnTimeout` | `e0004051`, `e00002d6` | `Timeout` |
| `kIOReturnAborted` | `e00002eb` | `Timeout` after our own timeout, else `Os` |
| `kIOReturnOverrun` | `e00002e8` | `Overflow` |
| `kIOReturnNotOpen` | `e00002cd` | `NotClaimed` |
| `kIOReturnBadArgument` | `e00002c2` | `InvalidArgument` |
| `kIOReturnUnsupported` | `e00002c7` | `Unsupported` |
| anything else (including `e00002c9`) | | `Os(code)` |

The system's own printing software may hold the interface; that appears as
`Busy`, with a message suggesting the OS queue for this device be paused.

## Serial redaction

Only the named properties above are read. The serial goes straight into
`SerialNumber`. The crate never calls a whole-dictionary property read and never
reads `UsbDeviceSignature`, whose bytes embed the serial.

## Capabilities and build

```json
"capabilities": [
  {"category": "ffi", "action": "call", "target": "IOKit",
   "justification": "Enumerate and transfer with USB devices."},
  {"category": "ffi", "action": "call", "target": "CoreFoundation",
   "justification": "Build matching dictionaries and read named registry properties."}],
"banned_construct_exceptions": [
  {"construct": "unsafe_code", "language": "rust",
   "justification": "Calls through IOKit C interfaces, confined to the ffi, device, transfer and system modules."}]
```

`BUILD_mac` runs tests, clippy, docs and capability checks; `BUILD` on other
systems runs only what compiles there.

## Evidence

| ID | Property | Mutant it kills |
|---|---|---|
| UM-P1 | every `IOReturn` maps; only 0 is success | `_ => Ok` |
| UM-P2 | for any duration the fake sees non-zero millisecond timeouts | truncating conversion |
| UM-P3 | chunked writes arrive in order; on failure `transferred_at_least` equals completed chunks | counts the failed chunk |
| UM-P4 | every acquired object is released exactly once on all paths | early return skips release |
| UM-P5 | a reported length larger than the buffer is an error, never used to slice | trusts `wLenDone` |
| UM-P6 | a bad IN length causes no C call | checks after reading |
| UM-P7 | the fake sees only the allowed property names; a canary serial reaches no output | dumps all properties |
| UM-P8 | after an overrun a clear-stall call precedes the return | returns `Overflow` with the pipe halted |

- E4 fuzz (semantic / black-box-uninstrumented): scripted return codes, sizes
  and descriptor bytes through `FakeIoKit`; 20,000 cases in the BUILD.
- Hostile: null interface pointer with a success code, oversized out sizes,
  garbage descriptors, pipe count 255, property of the wrong CF type.
- Fake: `FakeIoKit`; injects each mapped return code per call, short and
  oversized lengths, plug-in and query failures, disappearance between scan and
  open.
- Miri: `cargo +<pinned nightly> miri test -p usb-host-macos` (fake tests). Run
  locally and recorded in the README; no new per-PR CI job is assumed.
- SAT/Warrant candidates: the `i32 -> UsbError` table and duration rounding.
  Fallback: `proved-over-model`. FFI code is `not-yet-provable` (foreign
  behaviour is outside any model we hold).
- Coverage: 95% target for the modules above the seam; line coverage on macOS
  is currently **unmeasured** and reported as such.
- Hardware acceptance (milestone 1): enumerate the printer; report its
  mass-storage mode when that switch is on; in printer mode claim the interface,
  read device id, port status and a status reply, and print.
