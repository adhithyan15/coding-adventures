- `start` no longer reads the agent package under the caller's lock (#22681).
  The first call verifies it on a preparation thread and returns; a later
  `start` commits the launch. `inspect` reports the host `Starting` with no
  process id meanwhile and never commits, and `stop` withdraws the request
  before anything is spawned. Verification failures are now returned by the
  committing `start`, not the first one, and a launch takes at least one more
  reconcile tick. A caller without the service reconciler must call `start`
  until `is_preparing` is false. Adds `is_preparing`, `LaunchGate` and
  `with_launch_gate`.
- At most four packages are verified at once
  (`with_max_concurrent_verifications`); the rest wait, oldest first. A
  verification that never returns keeps its slot and its host name until the
  daemon restarts. Adds `running_verifications` and `pending_launches`.
- Abandoning the previous broker's reservations moved to the new broker's
  relay thread, so a slow write no longer holds the lock. A failure is now a
  `BrokerLaunch` reported by `inspect`. The one-live-broker check also refuses
  a channel the new broker may write that an unfinished launch still holds.
  Binding resolution and the host spawn stay under the lock.
- A launch that fails after its broker's thread started keeps that broker's
  claim until the thread finishes.
