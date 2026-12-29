---
category: Testing & coverage
---

# Compare preserved artifact leaves when a parent adds evidence

An integration check initially compared the complete evidence-directory tree
with the old child. It stopped because the final parent legitimately added its
own qualification records. A different directory identity did not establish
that an existing artifact had changed.

Check every original leaf by its exact blob identity, and separately inventory
the parent's additions. Here all 156 existing evidence leaves remained exact.
Keep whole-tree equality for source/test directories that must not gain files;
do not weaken those checks to accommodate unrelated evidence additions.
