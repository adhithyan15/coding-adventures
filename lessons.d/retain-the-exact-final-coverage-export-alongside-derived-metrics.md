---
category: Testing & coverage
---

# Retain the exact final coverage export alongside derived metrics

The Rosie final coverage run retained a selected summary and annotated lines,
but left only an earlier run's raw export under the generic scratch filename.
Review could not independently bind the final tool metric, and a union of
annotated source lines had a different denominator.

Rerunning only LLVM export/report against the hash-verified final binaries and
profile reproduced the final metric. Its function-group line sum and rendered
unique-line union were both valid, different measures: closure lines overlap
their parent function in the former. The artifact now retains raw final output,
profile/tool/binary/source hashes and an explicit numerical reconciliation.

Persist each final raw export before deriving summaries, name runs explicitly,
and identify the metric's counting convention. A selected summary and a
renderer line count are not interchangeable evidence.
