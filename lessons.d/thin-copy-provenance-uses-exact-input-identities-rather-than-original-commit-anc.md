---
category: Repo policy / workflow reminders
---

# Thin-copy provenance uses exact input identities rather than original commit ancestry

A delivery review first verified every original input mode/blob, complete spec
prefix, unchanged prerequisite and actual merged dependency. It then added an
incorrect premise that the original warehouse commit must be an ancestor of
the delivery. Git correctly refused that premise: this spec-first delivery had
thin-copied the exact inputs onto a fresh baseline, preserving equivalence
without importing the original branch history.

Require ancestry for actual main and shelves that were normally merged. For a
thin-copy source reference, verify every selected input's exact Git mode/blob,
full preserved normative prefix, modified base inputs and recursive prerequisites.
Prove all other current-main paths unchanged and name every intentional delta.
Do not substitute common counts, matching names or a successful test run for
these identities. A failed ancestry assertion about a copied source is a proof
premise error, not evidence of a runtime vulnerability or permission to weaken
any real preservation check. Exact byte correspondence still does not qualify
native origin, source effects or consumer execution authority.
