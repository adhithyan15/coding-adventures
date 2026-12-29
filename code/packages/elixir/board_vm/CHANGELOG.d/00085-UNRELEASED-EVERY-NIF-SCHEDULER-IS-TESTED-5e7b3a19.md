- Tests: nothing proved that `Sim.exchange` runs on a dirty scheduler except a
  ticker that a multi-core machine would not stall. A wall-time test now
  measures a long run inside it (with a normal-scheduler NIF as the negative
  control), and a table traces every NIF to the scheduler it runs on, so a
  lost dirty flag fails. The ticker stays as a liveness check.
