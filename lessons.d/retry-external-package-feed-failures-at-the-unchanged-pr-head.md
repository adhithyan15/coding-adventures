---
category: CI & GitHub Actions
---

# Retry external package feed failures at the unchanged PR head

**What went wrong.** On PR #20428, the Windows qpdf installation failed because Chocolatey's public feed returned 504, 503, and 504. Linux and macOS passed. The failure was external to the source change, and the PR head was unchanged. The first Windows run was not evidence of a source regression.

**What fixed it.** Inspect the failed job logs and verify the exact PR head before acting. After confirming only the Windows package-feed failure and that the head is unchanged, retry the failed job only; do not restart successful jobs or alter source just to trigger CI. Attempt 2 is queued for this PR.

**What to do next time.** Classify the failure from the authoritative run and confirm the head first. Use the failed-jobs-only retry for a transient external feed error at the unchanged head. Keep source failures on the normal fix path, and preserve the CI attempt history.
