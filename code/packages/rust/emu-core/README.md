# emu-core

Emulator core of the verified-OS program ([VOS-005](https://github.com/adhithyan15/coding-adventures/issues/23435),
[EMU00](../../specs/EMU00-emulator-framework.md)): the section 4.0 shared
vocabulary, the bus map with validator use, bus access, the device trait
with static dispatch, and a RAM device.

## Class

**C** (contract component; the spine items in this crate follow the same
rules, EMU00 section 3.3): SH2-SH11, SH13-SH15. State is fixed capacity
(const sizes, closed enums); every operation is total (errors are values);
every transition is by value — a `Device` never borrows its state.

## What PR#1 holds

- `Width`, `Access`, `BusRequest`, `BusFault`, `BusReply` (EMU00 4.0).
- `BusMap`: ranges validated at construction (sorted, pairwise disjoint,
  no address wrap, non-empty). This is the executable half of
  `bus_disjoint`; the board validator (emu-image) is the other half.
- `bus_access`: routing plus unmapped / straddle / permission / width /
  alignment checks, with multi-unit accesses composed little-endian from
  unit accesses.
- `Device`: the trait every device implements (static dispatch, by-value
  state transitions). `RamDevice`: byte-addressed RAM.
- `Bus<D>`: one map plus a fixed device array; access threads state by
  value and returns the updated bus with the reply.

## Follow-ups (same issue)

Machine spine (`machine_step`), recording bus, trace ring, the toy
machine for X1, the board-closed device enum, and the `bus_lookup_ref`
log-time path (the current lookup is a linear scan; the claim is pinned
by comparing against the naive reference once both exist).
