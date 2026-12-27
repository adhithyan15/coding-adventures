- A running host's liveness reading is accepted up to one maximum heartbeat
  age ahead of the tick's clock sample (it was rejected as `FutureObservation`
  if even one nanosecond ahead), and the age comparison saturates. The
  supervisor's per-host request pump stamps frames while the tick runs
  (issue 22136). Start times and readings further ahead are still rejected.

