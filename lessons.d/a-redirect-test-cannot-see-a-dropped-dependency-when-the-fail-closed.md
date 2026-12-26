---
category: Testing & coverage
---

# A redirect test cannot see a dropped dependency when the fail-closed answer equals the right answer

**What happened.** Issue #22197 made the Go build tool's BUILD-front `-G`
marker pass run the git that `main` injects (`gitdiff.Source.Git`), with an
environment built from nothing. The first test set `GIT_DIR` to a decoy
repository in the test's own environment and checked that the changed BUILD
front was still marked ordinary. It passed. A negative control then replaced
`src.Git` with the zero value on the way to the pass, and the test still
passed: with no git, the pass fails closed by marking every front ordinary,
which is exactly the answer the test expected.

**Why.** A fail-closed default is designed to look like "more work". When the
correct answer for a fixture is also "more work", the test cannot tell
"used the injected dependency and got it right" from "never used it".

**Fix.** Add a test that observes the dependency itself, not only the
answer: inject a wrapper program that leaves a marker and then runs the real
git, plant a decoy `git` on `PATH`, and assert the marker appeared and the
decoy never ran, through the public entry point
(`GetChangedFilesWithStatus`), not just the inner helper.

**Do differently.** For every injected collaborator with a fail-closed zero
value, run the negative control "pass the zero value instead" before trusting
an answer-only test. If it still passes, the test needs an observation of the
collaborator being used (a recording fake, a marker file), or a fixture whose
correct answer differs from the fail-closed one.
