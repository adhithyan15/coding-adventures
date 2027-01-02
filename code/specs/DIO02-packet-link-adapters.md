# DIO02 — Packet link adapters

Parent: [DIO00](DIO00-fault-plan-and-device-link.md). Status: **specified only**.
`PacketStream` itself is part of `device-link` (DIO00) and is built; this spec
says how concrete packet transports map onto `PacketLink`.

## Purpose and layer

L2 adapters from a packet source to `PacketLink`. Crate name per adapter
(`device-link-<name>`), each `no_std + alloc` where its source allows.

| Source | `max_payload` | `delivery` | Notes |
|---|---|---|---|
| USB interrupt endpoint pair (USB00) | `wMaxPacketSize` | `Acked` | a read buffer is always `max_payload`; shorter buffers overrun and stall the pipe |
| UDP socket (future) | path MTU less headers, default 1200 | `Unacked` | loss, duplication and reordering are the dialect's problem; the adapter hides none of them |
| BLE GATT | see [DIO04](DIO04-ble-link.md) | | |

## Rules

1. An adapter never fragments inside `send`; that is `PacketStream`'s job.
2. Credit or flow-control schemes belong to the profile or dialect above the
   link, except where the transport itself defines them; then the adapter
   blocks `send` until credit exists or `Wait` expires, and reports `Busy` under
   `NoWait`.
3. `PacketStream` is only valid over a transport that keeps order and does not
   lose packets silently. Over `Delivery::Unacked` it must be an explicit choice
   (`PacketStream::new_lossy`), so nobody gets a "stream" with holes by
   accident. Built in `device-link`: `PacketStream::new` refuses such a link and
   returns it as `LossyTransport`.
4. Types, errors and lifecycle are those of DIO00; an adapter adds no error
   variants, mapping its own to `LinkError`.

## Dependencies, capabilities, hostile input

`device-link`, `mono-clock`, and the source crate, injected. Each adapter
declares only the operations it performs on the handle it is given; it opens
nothing itself. Every received byte is untrusted.

## Required before building

A fake source driven by `fault-plan` (drop, duplicate, reorder, short, stall,
disconnect), the DL-P properties of DIO00 run against the adapter, a fuzz target
on received packets (E4, 100,000 cases), coverage 95%.
