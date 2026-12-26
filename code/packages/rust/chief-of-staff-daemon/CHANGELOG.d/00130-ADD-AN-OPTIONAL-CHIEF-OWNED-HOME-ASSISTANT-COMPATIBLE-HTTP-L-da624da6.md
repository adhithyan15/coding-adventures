- Add an optional Chief-owned Home Assistant-compatible HTTP listener backed by
  the exact same restored durable D23 controller as model tools. Both listeners
  bind before serving and stop together; local HTTP authority provisioning is
  durable, idempotent, and fail-closed.
