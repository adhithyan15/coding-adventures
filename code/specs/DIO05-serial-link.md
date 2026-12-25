# DIO05 — Serial link

Parent: [DIO00](DIO00-fault-plan-and-device-link.md). Status: **specified only**.
Crate: `device-link-serial` (`std` adapter; `no_std` UART adapters over the
Board VM port contract, BVM14, come with that work).

## Purpose and layer

L2: `ByteLink` over UART, RS-232 and USB CDC-ACM ports.

## Public types

```rust
pub struct SerialOptions { pub baud: u32, pub data_bits: u8, pub parity: Parity,
                           pub stop_bits: u8, pub flow: FlowControl }  // None | RtsCts | XonXoff
pub struct SerialConnector { .. }   // Connector
pub struct SerialLink { .. }        // ByteLink, Delivery::Unacked
```

## Rules

1. `Delivery::Unacked`: unplugging may be invisible, and a write succeeds into
   the void. A device on such a link can only be known to have completed work if
   it says so on a return channel.
2. A transmit-only wiring is declared as `Direction::WriteOnly` by the caller;
   the adapter cannot detect it.
3. A CTS or XOFF hold that outlives `Wait` gives `Timeout` with
   `Progress::AtLeast(n)`.
4. `XonXoff` is refused for binary data unless the caller opts in explicitly,
   because control bytes would be eaten.
5. Options are validated before opening; unsupported values are
   `ConnectError::Unsupported`.

## Capabilities, hostile input, tests

Read and write on exactly the one port given. Incoming bytes are untrusted and
may be noise. Before building: a fake port with `fault-plan` (framing noise,
flow hold, short writes, vanish), DL-P properties, coverage 95%. The `board-vm`
byte-at-a-time UART traits get an adapter here rather than being adopted.
