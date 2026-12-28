# Medical training supervisor

A bounded launch transaction for standalone, specialist and router workers.
It authorizes an epoch, acquires run/shared-worker leases, requests a blocked
child, publishes that child's identity conditionally, then releases work.
Healthy existing workers are returned unchanged. Failed publication or release
aborts only the child owned by this invocation, then unwinds both leases.

```python
from medical_training_supervisor import supervise

# Supply all mandatory, already-scoped application services:
# outcome = supervise(command=argv, launch_decision=decide,
#     authorize_epoch=authorize, records=records, process_probe=probe,
#     run_lease=run_lease, worker_lease=shared_lease, storage_probe=storage,
#     scheduler=scheduler, log_sink=append_only_log)
```

`authorize_epoch()` returns an object with `qualification_sha256`; it must
independently verify the chosen source/runtime/data/scientific protocol.
`launch_decision(epoch, command, prior, probe, **flags)` validates exact prior
PID/start/command, failure/checkpoint eligibility and storage reserve. It returns
a prior/completed status, `queued_worker_busy`, `eligible_new`, or
`eligible_resume_complete_checkpoint_only`. Neither service has a library default;
a hash or provider's claim cannot manufacture actual qualification evidence.

Records expose `read_launch()` as `LaunchSnapshot(value, version)`,
`failure_present()`, `pipeline_complete()` and durable atomic
`publish_launch(record, expected_version=...)`. A conditional object service can
implement the same contract as disk. Lease factories return context managers;
a busy worker raises `BlockingIOError`. Storage exposes only `free_bytes()`.
Scheduler `spawn_blocked(command, lease, log, qualification, launch_mode=...)` must transfer the
actual shared lease and explicit `fresh`/`resume` mode to an owned child blocked
before work. The immutable launch record carries the same mode. Resume must
restore a validated complete checkpoint or refuse; fresh work must prove an unused
namespace, with a durable marker before first gradient. Missing latest state
alone never proves freshness. These are independently tested provider obligations. Its
`identity()` carries pid, start_ticks, exact command tuple and state;
`release()` and `abort_before_release()` act only on this child. Log is
append-only for this attempt. Providers must be scoped before injection.

No path, SDK, native backend, numerical dependency, discovery or retry exists
here. Empty direct capabilities cover only this core. Application-specific ports
are explicit manual bridges; generated enforcement and sandboxing are not claimed.
Callers must qualify real exclusion/CAS/durability, deadlines and child ownership.
The bounded call sequence does not bound provider wall time. This package grants
no training, TEST or promotion authority and does not replace frozen BERT/U1 code.

Run `PYTHONPATH=src python3 -S -m unittest discover -s tests -v`. Controls observe
ordering, both eligibility paths, busy/existing/complete/refused paths, spawn and
identity failures, CAS/release failures, owned-child abort and lease unwinding.
Native fixtures apply to the original private application, not automatically this
extraction. See SOURCE_PROVENANCE.json and ADJ-MEDICAL-TRAINING-SUPERVISOR.
