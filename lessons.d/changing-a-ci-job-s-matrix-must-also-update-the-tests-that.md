---
category: CI & GitHub Actions
---

# Changing a CI job's matrix must also update the tests that pin it, and a grep for them must not be truncated

**What went wrong.** PR #21421 removed the macOS leg from the Forme release
job's matrix. I updated the workflow, the gate script, its unit tests and the
docs, but missed `test_ci_gate_registry.py`, which pins the job body and loops
over `linux`, `macos` and `windows`. The only place that failed was the
`Repo-wide metadata contracts` job, a full CI round later. My search for
tests that referenced the job had been cut off by `| head -40`, and the output
was dominated by unrelated README matches, so the real hit was never shown.

**Fix.** The pinned test now iterates the two supported hosts and asserts that
macOS is absent from the uncommented lines of the job (the workflow keeps the
disabled entry as a comment, so a naive `assertNotIn` would trip on it).

**Do differently.** Before changing a workflow job, search the tests directly
and untruncated for the job id and its name: `grep -rln "<job-id>" code/scripts/tests`.
Never truncate a search whose purpose is to prove nothing else references
something. And run the tests under `code/scripts/tests` that mention the job
locally before pushing; the metadata job runs them all.
