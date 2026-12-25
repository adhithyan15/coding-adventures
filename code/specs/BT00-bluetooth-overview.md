# BT00 — Bluetooth: one layer for set-up, printers and debugging

| Field | Value |
|---|---|
| Subject | a generic, faultable Bluetooth layer: narrow traits, link adapters, backends, debugging tools |
| Parent | [PRN00](PRN00-composable-print-stack.md). Builds on [DIO00](DIO00-fault-plan-and-device-link.md), [DIO01](DIO01-mono-clock.md) |
| Split | this file: layers, crates, faults, security, phasing. [BT01](BT01-bluetooth-interfaces-and-links.md): traits, link mapping, printer profiles, framing. [BT02](BT02-bluetooth-backends.md): operating-system backends and D-Bus. [BT03](BT03-bluetooth-debugging.md): traces, captures, decoders, replay, CLI |
| First user | DIO12 (box as peripheral, phone as central) |
| Later users | Bluetooth receipt and label printers (the box or a computer as central) |
| Status | **Specification only.** The repo has `board-vm-bluetooth` (endpoint planning, a macOS central); none of the crates below exists |

> References to PRN15, PRN16, PRN25, PRN28 to PRN31 and DIO08, DIO11, DIO12 are
> to application-level specs that are not part of this set.

## What and why

Two quite different radios share the name:

| | Bluetooth Low Energy (LE) | Bluetooth Classic |
|---|---|---|
| Data model | GATT: services holding characteristics you read, write or subscribe to | RFCOMM channels, a serial-port emulation (SPP) |
| Shape for us | packets (`PacketLink`) | a byte stream (`ByteLink`) |
| Printers | many, with vendor-specific write and notify characteristics | many receipt and label thermal printers |

Code above the link must not care. A printer dialect that works over USB works
over either, through [DIO00](DIO00-fault-plan-and-device-link.md)'s links.

The second aim is **debugging**: when a printer misbehaves over the air we must
be able to see every operation and byte, decode captures from other tools, and
replay them without the printer.

## Layers

```text
 users        print-session (dialects)        edge-onboard (DIO12)       bt-tool (CLI)
                    | ByteLink                      | messages
 adapters     device-link-rfcomm  device-link-ble <- printer profile   bt-msg (framing)
                    |                  |                                  |
 traits (bt-core)  ClassicConnector  BleCentral, GattClient      BlePeripheral / GattServer
                   ------------------ Adapter (power, events), Bonds -------------------
 wrappers          bt-trace: the same traits, recording (BT03)
 backends          bt-bluez (+ dbus-wire) | bt-corebluetooth | iOS app core | WinRT | board | bt-fake
```

In PRN00 terms the adapters are **L2** beside `usb-printer-class`; the traits and
backends sit below them as the radio's equivalent of L1.

## Crates

Line counts are rough estimates including tests, not measurements.

| Crate | Holds | `no_std` | Estimate |
|---|---|---|---|
| `bt-core` | types, traits, errors, events | yes (`alloc`) | 800 |
| `bt-msg` | message framing over a `PacketLink` | yes | 500 |
| `bt-fake` | fake adapter, peers, radio, faults | yes | 2,000 |
| `device-link-ble` | GATT to `PacketLink`, pacing, printer profiles | yes | 800 |
| `device-link-rfcomm` | RFCOMM channel to `ByteLink`, `Connector` | yes | 250 |
| `dbus-wire` | minimal D-Bus client | no | 2,000–2,800 |
| `bt-bluez` | Linux backend | no | 2,000 |
| `bt-corebluetooth` | macOS backend | no | 1,500 (part exists) |
| `bt-trace` | recorder, trace format, replay peer | codec yes | 900 |
| `bt-decode` | btsnoop and HCI to GATT and RFCOMM decoders | yes | 1,800 |
| program `bt-tool` | scan, inspect, tail, decode, replay | no | 600 |

`board-vm-bluetooth` keeps its endpoint parsing and planning. Its `BleGattIo`
has no deadlines; it is left alone, and its macOS delegate code is the starting
point for `bt-corebluetooth`. Moving Board VM onto `bt-core` is a follow-up.

## Faults

Every trait has a fake driven by `fault-plan` and `SimClock`: `FakeAdapter`,
scripted `FakeGattPeer` and `FakeRfcommPeer`, a `FakeGattServer` with fake
centrals, and a `FakeRadio` joining them so two halves of a protocol run in one
test. Nothing is patched at run time.

| Id | Fault | Handling required | Recovery asserted |
|---|---|---|---|
| BF-1 | adapter off, missing or removed; permission denied | typed error and event, never "no devices" | adapter back: scan works |
| BF-2 | scan finds nothing, or too many devices | deadline; bounded result list | device appears |
| BF-3 | connect times out or is refused (`busy`) | typed error | next epoch connects |
| BF-4 | drop mid-write | `WriteError` with `AtLeast`; a print job is in doubt | new epoch; job not resumed |
| BF-5 | MTU stays 23, or differs after reconnect | chunk size re-read per epoch | |
| BF-6 | notifications lost, duplicated, reordered | framing or dialect detects it; no silent wrong state | fresh status read |
| BF-7 | notification queue overflow | link fails with `Protocol` | reconnect |
| BF-8 | write-with-response never completes | `Timeout`, "may have arrived"; no retry; no second outstanding write | link reopened |
| BF-9 | bonding lost, or the peer demands pairing | `NotBonded` / `AuthRequired`, shown to a person | paired again |
| BF-10 | service or characteristic gone after reconnect | `ProfileMismatch`; rediscover once | correct table: works |
| BF-11 | slow peer (backpressure) | writer blocks until the deadline; bounded memory | peer drains |
| BF-12 | two centrals; peripheral already taken | second refused without disturbing the first | first leaves |
| BF-13 | backend daemon restarts (Linux) | all handles die with `Disconnected` | re-register and re-advertise |

A seeded simulation runs a sender and a peer under random plans and checks: no
panic; every operation ends by its deadline; a byte stream delivered without an
error is a prefix of what was sent, when the profile uses acknowledged writes;
with no faults it is all of it; after the faults stop, a new epoch works.
Properties (E3, with mutants), fuzz (E4) on every decoder, hostile tests and
95 % coverage as [PRN00](PRN00-composable-print-stack.md). Real radios are
tested by hand and recorded in a quirks table; a fake passing proves nothing
about a device.

## Security

**Every byte from the radio is untrusted**, including advertising data, names,
UUIDs, descriptors and notifications. A device name is not an identity; an
address can be random or spoofed. Lengths are capped before allocation; scan
results, GATT tables, queues and reassembly buffers are bounded.

| Pairing | Protects against listening | Against a man in the middle |
|---|---|---|
| none | no | no |
| LE Secure Connections, Just Works | a passive listener | **no** |
| LE legacy pairing | **weakly or not at all** | only with a strong out-of-band key |
| numeric comparison, passkey (LE Secure Connections) | yes | yes, if a person really compares |
| Classic with a fixed PIN (common on printers) | weak | **no** |

So `BondState` and `LinkSecurity` are **data a backend reports, possibly
`Unknown`**, never an assumption. Anything secret is protected above the link
(DIO12). A Bluetooth printer is an unauthenticated device: a signed label stays
checkable (PRN16), but anything sent to it may be
read or altered by someone in range. Advertise no secrets and no names of sites
or people. Peer addresses and device names are personal data in logs: redact by
default.

Weakness rows ([VER15](VER15-weakness-registry.md); classes it lacks are
**proposed**), all `open`:

| CWE | Where | Evidence planned |
|---|---|---|
| 20, 502 hostile input | all decoders, D-Bus, btsnoop | fuzz, hostile tests |
| 400, 770 resource exhaustion | scan lists, queues, reassembly, captures | caps tested at limit and limit+1 |
| 287, 300 authentication, non-endpoint channel | never trust a name, address or bond | protocol layer tests |
| 319 cleartext transmission | link treated as open | DIO12 sealing; residual for printers |
| 532 secrets in logs | traces redact by default | secret-absence test |
| 200 information exposure | advertising contents | advertising-bytes test |
| 416, 787 memory safety | only the FFI crates (`bt-corebluetooth`, RFCOMM sockets) | isolated `unsafe`, review, Miri where it applies |
| 250, 269 excess privilege | Linux service user and D-Bus policy | deployment check |

**Capabilities.** Each crate declares scoped Bluetooth authority (one adapter,
one peer or service UUID) in `required_capabilities.json`. The capability schema
has no Bluetooth or D-Bus category yet (spec 13 gap).

## Phasing

| Step | Delivers |
|---|---|
| B1 | `bt-core`, `bt-fake`, `bt-msg` |
| B2 | `dbus-wire`, the GATT server half of `bt-bluez`, trace recorder: enough for DIO12 on the box |
| B3 | iOS central in the app core; `bt-tool` scan, inspect, tail |
| B4 | `bt-decode`, replay |
| B5 | central half: `device-link-ble`, printer profiles, `bt-corebluetooth`; first real BLE printer |
| B6 | RFCOMM (Linux, macOS); first real SPP printer |
| later | Windows; bare-metal boards |

## Follow-ups worth an issue (not filed)

* Board VM moves to `bt-core`, and `BleGattIo` gains deadlines or goes.
* Capability categories for Bluetooth, D-Bus, USB and serial.
* A quirks table of real Bluetooth printers, and a profile for each.
* Acquired file descriptors (`AcquireWrite`, `AcquireNotify`) for throughput.
* A pure-Rust host stack for bare-metal boards; the vendor SDKs are C, which the
  Rust-only rule excludes.
* The `ed25519` crate's variable-time scalar multiplication (found while
  choosing DIO12's key exchange).

## Open questions

| Question | Default |
|---|---|
| which Bluetooth printers to target first | none chosen; LE first |
| are Classic printers needed from a phone | assume no (iOS restricts them) |
