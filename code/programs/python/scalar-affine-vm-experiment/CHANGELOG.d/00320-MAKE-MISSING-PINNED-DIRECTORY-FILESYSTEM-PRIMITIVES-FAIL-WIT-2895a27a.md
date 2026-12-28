- Make missing pinned-directory filesystem primitives fail with a typed
  unsupported-backend error before reads or writes. Keep Windows runtime
  unsupported and explicitly test its no-side-effect refusal; run pure lifecycle
  tests there while retaining all POSIX filesystem and CLI oracles on Linux and
  macOS. This does not claim Windows runtime parity.
