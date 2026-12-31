# Changelog

## 0.1.0

- VOS-006a slice 1: `ConsoleDevice` (single data port at offset zero,
  byte width only) with output FIFO (`store` appends, refuses when full),
  input FIFO (`load` pops oldest, refuses when empty), host-side `feed`
  and board-side `drain`. The `emu-host` console and Warrant claims are
  follow-ups.
