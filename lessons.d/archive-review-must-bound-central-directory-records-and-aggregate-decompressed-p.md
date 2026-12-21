---
category: Security boundaries
---

# Archive review must bound central directory records and aggregate decompressed payloads

A dependency-review producer bounded compressed wheel downloads and each
licence file, but not central-directory records or the total licence bytes.
Review caught the gap before execution: many individually small selected files
could exceed the stated memory/disk/time budgets.

Preflight a bounded ordinary-ZIP central directory and count records before
constructing ZipFile objects. Bound each selected payload, each wheel's total
and the whole proposal's retained bytes. Check declared allocations before
reading and actual lengths afterward. A compressed-size limit and independent
per-file limits are not an aggregate decompression bound.
