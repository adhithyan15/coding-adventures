# Python Process Table

`coding-adventures-process-table` is a small, pure-Python HOS04a component for
stable process identities and caller-owned state labels. It stores a bounded
PID-ordered record table, optional earlier-parent references, state labels,
and exit results. It does not schedule processes or implement Unix process
lifecycle policy.

## Use

```python
from process_table import ProcessTable

table = ProcessTable(capacity=8, pid_limit=32)
created = table.apply({"kind": "create", "parentPid": None})
pid = created["pid"]
table.apply({"kind": "setState", "pid": pid, "state": "ready"})
snapshot = table.snapshot()
restored = ProcessTable.from_snapshot(snapshot)
```

`apply` returns one detached effect. Invalid input and semantic denials raise
`ProcessTableError` with a stable `.code` and leave the snapshot unchanged.
`snapshot()` and `records` return detached values; `from_snapshot()` validates
the complete canonical structure before restoring it.

## Boundaries

This library has no filesystem, subprocess, clock, scheduling, IPC, signal, or
syscall behavior. `created`, `ready`, `running`, `blocked`, and `exited` are
record labels. A caller owns transitions between nonterminal labels. Records
remain present until explicit `reset`; parent references are historical IDs,
not child lists. The package uses only the Python standard library at runtime.

The canonical `process-table-v1` corpus is replayed by a fixture-adjacent
external adapter during BUILD. That adapter reads repository JSON; this
library never does.
