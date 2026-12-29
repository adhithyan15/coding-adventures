## Unreleased: every exported function is netted

- Every function the extension exports, not only the serial ones, turns a
  Rust panic into `RuntimeError("native_panic: ...")` with the panic text
  escaped and cut short, instead of aborting the interpreter (#24263). The net
  is put on where the method table is built (`src/net.rs`), and
  `tests/test_net.py` makes every exported function panic to show it.
- A panic while the interpreter lock is released now takes the lock back on
  its way out.
- The BUILD deletes the probe-enabled library when its tests end, passing or
  not, so a failed run cannot leave it in `src/`.
