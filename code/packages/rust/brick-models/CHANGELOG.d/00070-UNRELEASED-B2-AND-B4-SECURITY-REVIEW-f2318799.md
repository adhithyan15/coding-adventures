## Unreleased (B2 and B4 security review)

- **Behaviour change.** `LatchCell::clock`, and likewise the `port-latch`, `input-sync`, `gpio` and
  `read-reg` models and `ReadRegCell`, panic for a width outside 1 to 16. A width of 0 used to
  return silently.
- `vga_timing`: the parameter checks of `machine_pins`, `machine_next`, `native`, `frame_pins`,
  `shape`, `VgaModel` (`new`, `wrong`, `eval`) and `VgaInRange` are now release-mode `assert!`
  (they were `debug_assert!`). All of them guard parameter ranges.

