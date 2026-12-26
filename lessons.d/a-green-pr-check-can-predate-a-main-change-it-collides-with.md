---
category: CI & GitHub Actions
---

# A green PR check can predate a main change it collides with, so a test can fail on main until the next PR touches its package

`build (windows-2025)` and `build (ubuntu-latest)` on #22739 failed in
`TestWeaknessRegistryGitDiffSelectsReporterAndDeletionKeepsOldPath`, a test the
PR did not touch. It already failed on main. #22712's CI had built its head
merged into a main without #22685; after both merged, the synthetic repository's
placeholder `evidence.bindings` met the code that now parses it. No later PR
had touched the Go build tool, so nothing ran the test.

When a test fails that your diff cannot affect, run it on a full checkout of
`origin/main`, then read the "HEAD is now at ... Merge A into B" line of the
culprit PR's job log to see which main it was really checked against. In test
fixtures, give a file the shape its reader parses, not placeholder text.
