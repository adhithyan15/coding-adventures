---
category: CI & GitHub Actions
---

# A build prerequisite does not necessarily make its special CI suite impacted

A docs-only edit to `VER-BACKLOG.md` selected the `products-site` repository
input consumer. The Go build tool correctly added its prerequisites so a fresh
worker could build that consumer. The CI registry then matched OS and Forme
special-job package clauses against the same prerequisite-closed set, selecting
Linux/Windows OS suites and the Forme release job without an impacted suite
package. The local plan discovered 6,536 packages and marked 62 affected; it
did not execute those jobs.

Keep BUILD scheduling and CI impact separate. Leave prerequisite closure in the
build plan; use an explicitly opted-in pre-prerequisite impact set for gates
whose purpose is to test changed packages and downstream dependents. Keep
default gates on their established affected-set semantics. Before submitting
the gate change, run a docs-only negative control and a real dependency-change
positive control, plus direct-path, force, and registry-self-change controls.
Do not remove package clauses just to silence a false positive: that can lose
legitimate downstream suite selection.
