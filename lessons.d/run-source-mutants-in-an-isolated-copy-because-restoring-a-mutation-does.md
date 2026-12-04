---
category: Testing & coverage
---

# Run source mutants in an isolated copy because restoring a mutation does not isolate the evidence

A mutation run briefly edited the feature worktree, then restored the file and
reran the clean tests. That proves the mutant was detected and the final source
passes, but the test was not isolated: builds can race with mutation changes,
and the checkout is no longer a stable control during the run. Treat that run
as invalid evidence even when the restored file hash matches.

For source-mutation evidence, create a detached sparse worktree at the exact
reviewed source commit and give it a distinct Cargo target directory. Apply the
mutant only in that copy, run the named discriminator test there, and retain the
mutant output and source hashes. Verify the primary checkout's commit, status,
and source hash are unchanged. Restore or remove only the isolated copy after
the receipt is saved. Keep a counting copy-provider test in the main suite so an
admission-before-copy fault has a direct, independently checked observation.
