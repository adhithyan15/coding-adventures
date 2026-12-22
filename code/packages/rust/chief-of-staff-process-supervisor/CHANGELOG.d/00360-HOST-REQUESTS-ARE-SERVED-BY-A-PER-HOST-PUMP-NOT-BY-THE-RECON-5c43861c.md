- **Host requests are served by a per-host pump, not by the reconcile tick**
  (D18R, host-request pump; issue 22136). Each owned instance starts a
  `host-pump` thread, after its broker and dispatch worker, which alone reads
  the instance's record queue, authenticates frames, applies the request
  budget and hands requests to the broker relay or dispatch worker. Before,
  `drain_records` ran only inside `refresh` (so only on a tick): every round
  trip waited up to one tick, and a host blocked on its reply could not
  heartbeat, so at the spec's 5 s interval a four-round-trip step was stopped
  as stale. `refresh` now only absorbs the pump's state, ends a host whose
  pump recorded a fault, and reaps. The pump never takes the control-plane
  lock and never waits on a dispatcher. It is joined (bounded) when its
  instance ends; `running_host_pumps()` reports live pumps for tests and the
  audit record.
