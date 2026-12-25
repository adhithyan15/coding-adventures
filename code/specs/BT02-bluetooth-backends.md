# BT02 — Bluetooth backends

Parent: [BT00](BT00-bluetooth-overview.md). Traits:
[BT01](BT01-bluetooth-interfaces-and-links.md). Status: **specified only**.
Rule: Rust only, no C sources or C library links; operating-system interfaces
are reached through small Rust crates. The one exception is the thin Swift app.

| Platform | Central | Peripheral | Classic | Choice |
|---|---|---|---|---|
| Linux (the box) | yes | **first** | RFCOMM | BlueZ over D-Bus, own client |
| macOS | yes | later | serial device, as today | Rust over the Objective-C runtime |
| iOS | **first** | no | not for ordinary accessories | Swift in the app core |
| Windows | later | later | later | WinRT, unspecified |
| bare-metal boards (ESP32 class) | later | later | chip dependent | needs a Rust host stack; open |

Every backend passes the same conformance suite, run against `bt-fake` first;
on hardware it is run by hand and the result recorded.

> References to PRN15, PRN16, PRN25, PRN28 to PRN31 and DIO08, DIO11, DIO12 are
> to application-level specs that are not part of this set.

## Linux: BlueZ over D-Bus

The widely used Rust BlueZ crates link the C `libdbus`, and third-party D-Bus
crates are not on the repo's dependency allow-list. `dbus-wire` is ours, over
`std::os::unix::net::UnixStream`, with no `unsafe`.

### The subset

| Part | Needed |
|---|---|
| transport | the system bus Unix socket only |
| authentication | SASL `EXTERNAL`, then `BEGIN`; `Hello` |
| marshalling | both directions: byte, bool, integers, string, object path, signature, array, struct, dict entry, variant; alignment; little-endian out, either order in |
| messages | method call, return, error, signal; serials; reply matching with deadlines |
| client | call methods, `AddMatch`, receive signals |
| server | **answer calls** on objects we export: BlueZ calls us to read our GATT tree and to deliver writes |
| interfaces | `ObjectManager`, `Properties` (both directions), `Introspectable` minimal |
| left out | file descriptor passing, other transports and auth methods, code generation from XML |

Limits: message 1 MiB (the protocol allows far more), nesting depth 32, array
and string lengths checked against the bytes present, bounded signal queue.
Malformed input closes the connection. Fuzzed (E4). The same crate serves the
network service calls of DIO12.

**Estimate:** 2,000–2,800 lines including tests (marshalling 800–1,100,
connection, auth and dispatch 500–700, exported objects 300–400, tests the
rest). An estimate, not a measurement.

### BlueZ objects used

| Role | Interfaces |
|---|---|
| adapter and events | `org.bluez.Adapter1`, `ObjectManager` signals, `Properties` |
| central | `Adapter1.StartDiscovery`/`SetDiscoveryFilter`, `Device1`, `GattService1`, `GattCharacteristic1` (`ReadValue`, `WriteValue` with `type`, `StartNotify`) |
| peripheral | we export `GattService1`/`GattCharacteristic1` objects and register them with `GattManager1`; we export `LEAdvertisement1` and register with `LEAdvertisingManager1` |
| bonds | `Device1.Paired`, `RemoveDevice`; an `Agent1` only if pairing is ever needed |

Consequences to handle: `StartNotify` does not say which central subscribed, so a
value change may reach all; write options carry the central's object path; a
daemon restart invalidates every registration (BF-13). The service runs as an
unprivileged user allowed by a D-Bus policy file, not as root.

Without descriptor passing, throughput of writes without response has no
backpressure signal; `Window` pacing covers it until `AcquireWrite` is added.

The interface names follow the BlueZ D-Bus documentation as remembered;
**verify against the version on the target system** before building.

RFCOMM on Linux uses Bluetooth sockets through the `libc` crate (allow-listed),
in one small `unsafe` module.

## macOS

**Choice: Rust through the Objective-C runtime (`objc-bridge`),** not a Swift
shell. A working central of this kind is already in `board-vm-bluetooth`; the
command-line tools have no user interface, so a Swift shell would add a second
language and a process boundary for nothing; the Swift exception is for UI.
Cost: `unsafe` delegate code, kept in one crate, and callbacks pumped on the main
thread (the existing adapter's restriction). The system asks the user for
Bluetooth permission for the running program; behaviour for an unsigned
command-line tool is **unverified**.

Classic printers appear as `/dev/cu.*` serial devices after pairing in system
settings, as the existing adapter does.

## iOS

CoreBluetooth lives in the Swift app core behind a protocol
(`GattTransport`: scan, connect, write, notifications, MTU) with a fake, so the
screens' state machine is tested on a computer. **Framing, messages and
cryptography are not reimplemented in Swift**: they are the Rust crates
(`bt-msg`, `edge-onboard`) behind a small foreign-function interface, so the
phone and the box run the same code. iOS does not give a third-party app a
serial-port channel to ordinary Classic accessories (only certified ones, through
another framework), so phone printing means LE printers.

## Windows and boards

Windows: WinRT Bluetooth, later, behind the same traits; nothing specified.
Boards: `bt-core`, `bt-msg` and `bt-fake` build without `std`; a radio backend
waits for a Rust host stack, since the vendor kits are C.
