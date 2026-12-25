# DIO04 — Bluetooth links

Parent: [DIO00](DIO00-fault-plan-and-device-link.md). Status: **specified only**.
Crate: `device-link-ble`, over the `GattClient` trait of
[BT01](BT01-bluetooth-interfaces-and-links.md), which replaces the
`board-vm-bluetooth` `BleGattIo` shape this file first assumed (types below that
name `BleGattIo` are superseded). The layer as a whole is
[BT00](BT00-bluetooth-overview.md).

## Purpose and layer

L2. Two different radios, two different shapes:

| Transport | Shape | `delivery` |
|---|---|---|
| BLE GATT (write characteristic + notify characteristic) | `PacketLink` | `Acked` with write-with-response, `Unacked` without |
| Bluetooth classic SPP (RFCOMM) | `ByteLink` | `Buffered` |

## Public types

```rust
pub struct GattProfile { pub service: Uuid, pub write: Uuid, pub notify: Uuid,
                         pub write_mode: WriteMode }  // supplied by the driver, never guessed
pub struct GattLink<G: BleGattIo> { .. }              // PacketLink
pub struct GattConnector<..> { .. }                   // Connector
```

## Rules

1. `max_payload` is `ATT_MTU - 3`, read after MTU negotiation; if unknown it is
   20.
2. Notifications arriving while nobody reads go to a bounded queue; overflow
   makes the link fail with `Protocol` (a silently dropped status byte would
   corrupt framing).
3. A lost acknowledgement leaves the write ambiguous: `LinkError::Timeout`
   after an attempt means "may have arrived".
4. Disconnection ends the epoch; pairing and bonding are not handled here.
5. `BleGattIo` as it exists has no deadline parameter; the adapter needs one
   added or a bounded-wait wrapper before it can honour `Wait`. This gap is
   recorded so the adapter is not built on an unbounded call.

## Capabilities, hostile input, tests

Declares the Bluetooth operations on one peer address. Every notification byte
is untrusted. Before building: a fake `BleGattIo` driven by `fault-plan` (drop,
duplicate, disconnect mid-write, MTU change), DL-P properties, E4 on the
notification path, coverage 95%.
