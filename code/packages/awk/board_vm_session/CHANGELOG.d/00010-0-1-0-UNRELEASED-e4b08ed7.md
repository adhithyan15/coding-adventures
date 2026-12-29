## 0.1.0 (unreleased)

### Added

- `src/bvm.awk`: a POSIX AWK client for `board-vm-session` over two FIFOs,
  with a program builder, per-exchange watchdog and quoted shell arguments.
- `examples/blink.awk`, and `experiments/iterate.awk` for the BVM20 live
  iteration-latency runs, with a check that its modules are byte-identical to
  the Rust host's.
- A shell test runner with a scripted fake session, real `sim://` sessions, a
  name lint and a line-coverage instrumenter.
