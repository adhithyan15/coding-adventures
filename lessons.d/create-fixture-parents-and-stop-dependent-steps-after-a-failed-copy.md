---
category: Repo policy / workflow reminders
---

# Create fixture parents and stop dependent steps after a failed copy

The D21l test-copy script wrote five files, then failed because the new
`tests/fixtures` parent did not yet exist. Its orchestrator printed the nonzero
result but continued to staging, commit and the Go red. Staging and commit
failed; the real selector red ran against uncommitted tests. That output is
retained as an intermediate check, not the committed tests-before-code proof.

Inventory the partial state before recovery. Verify completed files against
the intended source, create the missing parent, then finish only the remaining
copies. Check every command's exit code and stop dependent steps on failure;
printing a tool result does not propagate failure. Collect yielded commands
before staging their output. Commit the complete tests and rerun the meaningful
selection red before importing implementation; preserve both results honestly.
