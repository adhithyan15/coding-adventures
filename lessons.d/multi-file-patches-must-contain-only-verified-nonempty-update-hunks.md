---
category: Repo policy / workflow reminders
---

# Multi-file patches must contain only verified nonempty update hunks

A multi-file compatibility edit included a placeholder changelog update with
an empty hunk. The patch tool rejected the operation before changing files.
An earlier attempt similarly guessed changelog context instead of reading it.

Read each target first, submit only actual verified hunks, and leave no empty
update section for a later edit. Inspect the tool result and working tree after
a failed patch; do not assume its earlier file sections were applied. Retry
only the intended edits against the observed contents. Keep documentation-only
follow-ups separate when their context has not yet been read.

An accounting-evidence documentation follow-up repeated the same mistake with a
no-op README heading hunk: it assumed `# safex-vm`, while the real heading had a
descriptive suffix. Verification refused it without edits. Read the actual
heading or paragraph first, and submit only the intended nonempty update.
