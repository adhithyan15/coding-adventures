# storage-leveldb-bootstrap-retry-execute

This package applies the canonical actions from
`storage-leveldb-bootstrap-retry-plan` through caller-supplied callbacks. It
contains no operating-system adapter and does not open a database or transfer a
directory lease.

`Apply` recomposes the plan from the supplied detached snapshot and limits,
then executes only those canonical names and ordered actions. `Directory`
implementations must bind all callbacks to one held directory identity, open
existing final components without following symlinks, create exclusively, and
publish with an atomic no-replace operation. Handles returned by callbacks
belong to `Apply` and are closed exactly once, including a nonnil handle
returned together with an error.

The receipt separates confirmed publication from uncertain visibility. A
publication callback error can follow an effective rename, so
`CurrentMayBeVisible` is set before attempting that callback. Once all actions
complete, `ReadyForOpen` indicates that a higher-level owner may proceed with
normal database open/recovery while preserving its existing lease. This
executor never retries a failed callback during the same call.
