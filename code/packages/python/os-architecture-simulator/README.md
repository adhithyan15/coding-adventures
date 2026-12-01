# OS Architecture Simulator

This package implements the HOS03 deterministic semantic event machine. A
profile supplies JSON state and a pure `(state, tick, stimulus) -> transition`
reducer; the machine owns stimulus order, logical ticks, profile state,
ordered effects, and replayable snapshots. The machine has no wall clock,
randomness, filesystem, device, or instruction-set access.

## Use

```python
from os_architecture_simulator import Machine, BatchMonitorProfile

machine = Machine(BatchMonitorProfile())
machine.inject({"kind": "job.submit", "data": {"id": "build", "serviceTicks": "1"}})
step_effects = machine.step()       # same transition as machine.run(1)
checkpoint = machine.serialize()   # JSON with state, pending input, and history
restored = Machine.restore(BatchMonitorProfile(), checkpoint)
```

When the input queue is empty, `step()` and each unit of `run(n)` supply a
`clock.tick`. Budgets count transitions. A failed transition leaves machine
tick, state, queue, history, and trace unchanged. Public state, event, and
snapshot values are detached copies. Restore validates the snapshot and
replays its history with the matching profile before accepting pending input.

Stimuli and effects are typed `Stimulus`/`Effect` records with a nonempty
`kind` and a JSON-record `data` field. Snapshot envelopes have exactly the
version, profile, tick, state, pending stimuli, and consumed history fields.

The package includes two intentionally synthetic examples: a FIFO batch
monitor and a capability-checked round-robin message scheduler. They exist to
exercise a shared profile contract; neither is a historical or production OS.
The canonical shared cases live in `code/specs/fixtures/os-architecture-v1/`.
The external Python verifier reads that fixture; the reusable package itself
has no host filesystem capability.

## Portable input and implementation limits

JSON values are null, booleans, finite numbers, strings, arrays, and plain
records with string keys. Python preserves accepted integer values as `int`,
but rejects magnitudes above the largest finite binary64 value so other JSON
runtimes can still parse them as finite numbers. This is a magnitude boundary,
not a safe-integer restriction. Values are copied and validated: depth is at
most 64, each normalized value has at most 100,000 nodes, and each string or
key has at most 1,000,000 UTF-16 code units.

The entire snapshot envelope—including its metadata, state, pending queue, and
history—is subject to the same depth, node, key, and aggregate-text bounds.
The constructor, `inject`, and each step check the resulting snapshot before
committing; the machine therefore rejects an initial state or mutation that
would make its snapshot exceed those limits. Cached state, pending, and history
metrics make these prospective checks constant-time instead of rescanning the
full history on every transition. Restore validates its complete envelope
before replaying history.

The implementation also limits a single run to 1,000,000 transitions, logical
ticks to JavaScript's maximum safe integer, pending items and replay history to
1,000,000 each, and aggregate text to 10,000,000 UTF-16 code units. These are
Python implementation bounds; HOS03 does not define shared numeric extremes or
an aggregate-text cap. The snapshot envelope can therefore fill before a
per-call run budget. These limits are not claims of full-range parity with Go
or TypeScript.

The public contract is documented in `code/specs/HOS03-modular-os-simulation.md`.
This simulator is not a CPU, bus, board, device model, Unix implementation, or
Verified OS runtime.
