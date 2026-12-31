# Changelog

## 0.1.0

- VOS-005 PR#1: section 4.0 vocabulary (`Width`, `Access`, `BusRequest`,
  `BusFault`, `BusReply`), validated `BusMap` construction (sorted,
  disjoint, no wrap, non-empty ranges), `bus_access` routing with
  unmapped/straddle/permission/width/alignment checks and little-endian
  unit composition, the `Device` trait (static dispatch, by-value state)
  and a `RamDevice`. Machine spine, recording bus, trace ring and the
  toy machine are follow-ups.
