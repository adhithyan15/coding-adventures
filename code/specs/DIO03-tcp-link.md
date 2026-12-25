# DIO03 — TCP link

Parent: [DIO00](DIO00-fault-plan-and-device-link.md). Status: **specified only**.
Crate: `device-link-tcp` (`std`), over the repo's `tcp-client`.

## Purpose and layer

L2: a `ByteLink` and a `Connector` for raw TCP, as used by port-9100 style
endpoints and as the carrier under HTTP-based protocols.

## Public types

```rust
pub struct TcpConnector { /* host, port, options; the injected network capability */ }
impl Connector for TcpConnector { type Link = TcpLink; .. }
pub struct TcpLink { .. }        // ByteLink: Bidirectional, Full, Delivery::Buffered
```

Errors are `LinkError` and `ConnectError` (DIO00): refused and unreachable map
to `NotFound`, reset and broken pipe to `Disconnected`.

## Rules

1. A successful write, and even a clean close, proves only that the local
   kernel buffered the bytes: `Delivery::Buffered`. A caller must treat an error
   after any write as ambiguous.
2. Write failures report `Progress::AtLeast(n)`, where `n` is what the kernel
   accepted.
3. Every socket operation carries the remaining time of `Wait`; none blocks
   without a timeout. `NoWait` uses non-blocking mode.
4. No automatic reconnect and no retry of writes.
5. Name resolution happens in `connect` and is bounded by the same deadline.
6. No TLS here; a TLS link is a separate wrapper over `ByteLink`.

## Dependencies, capabilities, hostile input

`device-link`, `mono-clock`, `tcp-client`. `required_capabilities.json`:
outbound network connect, scoped to the host and port the connector was built
with; no listen. Reads are bounded by the caller's buffer; a peer that floods or
never answers is handled by the caller's deadline and poll bounds.

## Required before building

A loopback fake server driven by `fault-plan` (reset, half-close, stall, short
read), the DL-P properties, and a `no_std` check that nothing above the adapter
gained a `std` dependency. Coverage 95%.
