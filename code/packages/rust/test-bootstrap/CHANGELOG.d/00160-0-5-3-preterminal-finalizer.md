# 0.5.3 — Optional preterminal finalizer

Added an opt-in runner API that invokes a one-shot finalizer before the last TAP
result and before the evidence `finish` callback. A failed finalizer or opt-in
protocol bailout leaves the run incomplete and publishes no complete outcomes.
Existing runner APIs and their output remain unchanged.
