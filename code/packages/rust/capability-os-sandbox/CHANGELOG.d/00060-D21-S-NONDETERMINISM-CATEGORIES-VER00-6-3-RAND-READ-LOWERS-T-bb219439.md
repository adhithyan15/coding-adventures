- **D21's nondeterminism categories** (VER00 §6.3). `rand:read` lowers to
  `<os>.host_broker.entropy`, Brokered on every OS (superseded by #22161:
  now `ambient`, not enforced), the same shape as the
  clock: no primitive scopes `getrandom` or `/dev/urandom`, and a broker
  that serves entropy is also what lets a simulated host seed it.
  `thread:*` and `ui:*` lower to `<os>.thread.unenforceable` and
  `<os>.ui.unenforceable`, Unsupported on every OS including portable. A
  plan holding one fails `launch_preconditions` with `UnsupportedRule`,
  never a silent downgrade (S-P3).

