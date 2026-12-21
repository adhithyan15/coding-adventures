---
category: CI & GitHub Actions
---

# GitHub connector job reads must use the supported workflow-run jobs collection

During PR babysitting, direct `actions/jobs/<job-id>` reads returned the
connector's `INVALID_ARGUMENT` URL-allowlist error. The read-only connector
supports the workflow-run jobs collection used by the existing workflow, not
every GitHub REST endpoint that happens to expose similar data.

Read `actions/runs/<run-id>/jobs?per_page=100` through the supported tool and
select the already observed job ID/name from that collection. Inspect each
settled batch result; one unsupported read must not hide a successfully
retrieved PR snapshot or be mistaken for a CI failure. An unsupported URL is
not an automatic approval-review rejection, and a queued job with no assigned
runner is not a successful gate.
