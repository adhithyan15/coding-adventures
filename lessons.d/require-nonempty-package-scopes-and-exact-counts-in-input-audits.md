---
category: Repo policy / workflow reminders
---

# Require nonempty package scopes and exact counts in input audits

A read-only preflight compared two Git snapshots under the registry prefix and
a guessed generator directory. The nonexistent second prefix selected nothing,
so byte equality passed while only twenty of the expected forty-one inputs had
been compared. The printed count exposed the gap before implementation or PR
changes; the initial all-input claim was not a verified pass.

Preserve that incomplete observation separately. Discover actual tracked package
paths, require each selected scope to be nonempty, assert the expected twenty
registry plus twenty-one generator entries, then compare every exact mode/blob.
Two matching inventories that omit a required root do not prove its inputs were
checked. Bind the complete scope and counts to explicit source revisions; these
identities still do not establish authentic origin or complete effects.
