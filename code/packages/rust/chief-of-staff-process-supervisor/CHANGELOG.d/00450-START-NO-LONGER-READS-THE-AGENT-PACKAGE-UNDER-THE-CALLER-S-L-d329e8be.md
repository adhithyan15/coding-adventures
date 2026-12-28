- `start` no longer reads the agent package under the caller's lock (#22681).
  The first call verifies it on a preparation thread and returns; a later
  `start` commits the launch. `inspect` reports the host `Starting` with no
  process id meanwhile and never commits, and `stop` withdraws the request
  before anything is spawned. Verification failures are now returned by the
  committing `start`, not the first one, and a launch takes at least one more
  reconcile tick. A caller without the service reconciler must call `start`
  until `is_preparing` is false. Adds `is_preparing`, `VerificationGate` and
  `with_verification_gate`.
- Abandoning the previous broker's reservations moved to the new broker's
  relay thread, so a slow write no longer holds the lock. A failure is now a
  `BrokerLaunch` reported by `inspect`. The one-live-broker check also refuses
  a channel the new broker may write that an unfinished launch still holds.
  Binding resolution and the host spawn stay under the lock.
