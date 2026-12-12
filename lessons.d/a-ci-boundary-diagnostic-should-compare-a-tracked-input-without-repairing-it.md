---
category: CI & GitHub Actions
---

# A CI boundary diagnostic should compare a tracked input without repairing it

When a CI test says a tracked repository input is missing even though the
checkout is expected to contain it, first locate the stage where its identity
changes. Compare the committed blob, index state, and Git-normalized worktree
blob at checkout, after setup, immediately before the consumer, and at the
consumer's original failure. Report only bounded identity facts. Keep the
consumer's failure unconditional and never restore, synthesize, skip, or
weaken the input contract to make the job pass. A staged diagnostic narrows
the cause; it is not itself a fix for an unexplained hosted-runner failure.
