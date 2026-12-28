# Medical training supervisor transaction

## Scope

Publish the bounded launch transaction separately from native schedulers, storage,
qualification producers and model code. The caller injects a decision function and
already-scoped services; the library acquires no path, process, network, clock,
credential or numerical backend. Disk and a conditional object service can supply
the same record contract. Generated capability bridges are not available for these
application-specific operations: this slice uses explicit narrow manual ports,
without claiming a sandbox or generated/runtime enforcement.

## Transaction

1. Authorize the exact source/runtime epoch before acquiring the run lease.
2. Read one launch snapshot and preserved failure/completion flags. Ask the injected
   decision function to inspect an existing process before requesting the worker lease.
3. Return existing/complete/refused decisions unchanged. A busy worker lease queues
   work without spawning, cancellation or replacement.
4. Under both leases, re-run the decision with observed storage. Only new or
   completed-checkpoint-resume eligibility permits spawning.
5. Scheduler.spawn_blocked returns only this invocation's child, blocked before work,
   with the worker lease and explicit fresh/resume mode transferred. Verify its exact
   command and non-zombie state; persist the same mode in the conditional record.
6. Conditionally publish PID/start ticks/command/qualification against the snapshot
   version. Release work only after publication succeeds. Any failure before release
   aborts only this owned blocked child, then unwinds the leases.

## Provider obligations and limits

The decision service owns source/runtime qualification, exact prior PID/start/command
validation, failure diagnosis, checkpoint eligibility and storage budgets. Resume must require a
complete validated checkpoint; fresh work must prove an unused namespace and persist
a marker before first gradient. Missing latest state alone never proves freshness. Records own
atomic durable compare-and-swap; leases own real exclusion and transfer; scheduler owns
blocking, exact identity, release/abort semantics and cleanup. Providers must attenuate
resources before injection. Neither a hash nor an interface authenticates providers.
The core makes a bounded number of calls; it cannot bound a provider's wall time.

Tests must independently observe ordering, busy/existing/complete paths, both eligibility
paths, storage refusal, wrong snapshots/child identities, failed publication/release,
owned-child abort and lease unwinding. No training, final TEST selection or model
promotion authority follows. Native lifecycle proof and full application qualification
remain separate under issues#23828/#23823.
