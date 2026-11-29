# Virtual Deadline Queue

A small pure-Python implementation of the HOS04d v2 virtual deadline queue.
It stores timers against explicit caller-supplied virtual time, orders equal
deadlines by monotonically allocated timer ID, and validates replayable
snapshots before restore. It never reads a host clock or sleeps.

```python
from virtual_deadline_queue import TimerQueue

queue = TimerQueue(capacity=4)
scheduled = queue.apply(
    {"kind": "schedule", "delay": 5, "payload": {"task": "build"}}
)
expired = queue.apply({"kind": "advance", "to": 5})
snapshot = queue.snapshot()
restored = TimerQueue.restore(snapshot)
```

Operations return `{"ok": result}` on success and
`{"error": code, "unchanged": true}` on rejection. Invalid constructor
capacity and invalid snapshots raise `QueueError`; inspect its `code` field.
Snapshots and returned records are detached JSON values. The contract and
language-neutral test vectors are in `code/specs/HOS04d-virtual-deadline-queue.md`
and `code/specs/fixtures/virtual-deadline-queue-v2/`.

When parsing raw JSON that will be passed to integer operation fields, use
`json.loads` with `parse_int=Decimal` and `parse_float=Decimal`. This preserves
the source token so a fraction near the safe-integer boundary cannot round to
an apparently integral Python float before validation. The queue converts
payload numbers to finite binary64 values when it stores them.

This is a timer data structure, not a process scheduler or an operating-system
runtime. The owner decides what to do with returned expirations.
