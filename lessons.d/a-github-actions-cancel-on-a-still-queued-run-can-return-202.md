---
category: CI & GitHub Actions
---

# A GitHub Actions cancel on a still-queued run can return 202 and silently not take effect

### What went wrong

While parking queued runs to relieve a saturated queue, a cancel request on a
run that had not started could answer `202 Accepted` and leave the run queued.
The script counted the `202` as success, so the run stayed in the queue and
later took a runner.

### What to do

- **A `202` means the cancel was accepted, not that it happened.** Read the run
  back and require `status == completed` before counting it as cancelled.
- **If it is still queued, use the force-cancel endpoint**
  (`POST /repos/{owner}/{repo}/actions/runs/{run_id}/force-cancel`), then read
  the run back again.
- A scheduler that parks runs must do both steps itself, and report a run it
  could not confirm instead of assuming it is gone.
