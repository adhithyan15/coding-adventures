---
category: CI & GitHub Actions
---

# An absent aggregate gate does not mean its detection job remains queued

The P0b watcher read fresh required checks, where only the books gate was visible. A later progress update reused an earlier queued detection status and incorrectly inferred that CI had not started. In fact detection, the Windows build and both Kiln pilots had passed; the aggregate CI gate had not registered yet.

Read current-head workflow/job states before naming a queued or running stage. Required-gate absence is neither queued-detection evidence nor a green full run. Preserve the exact head check and inspect current leaf failures as well as required gates. The local read-only watcher now records all checks and CI leaf states, without cancelling runs or bypassing gates.
