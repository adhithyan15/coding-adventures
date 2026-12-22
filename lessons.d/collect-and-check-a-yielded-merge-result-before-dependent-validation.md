---
category: Repo policy / workflow reminders
---

# Collect and check a yielded merge result before dependent validation

A yielded merge completed with an allowance-file conflict. The orchestration
printed that result and immediately ran ancestry validation and tests without
checking the exit code first. The ancestry check correctly failed because the
third reviewed head was not yet committed as a merge parent. Passing tests on
the merged code did not establish valid shared metadata or a completed merge.

Collect the mutation result in a separate step and require exit zero before
dependent operations. On conflict, inspect both intended edits, resolve the
exact shared contract, commit the merge, then verify ancestry/blobs/metadata
and rerun the affected checks on the completed head. Never retroactively call
the failed intermediate proof successful or use a green test to infer a merge.
