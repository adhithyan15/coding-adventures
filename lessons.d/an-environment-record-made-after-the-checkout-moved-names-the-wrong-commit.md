---
category: Testing & coverage
---

# An environment record made after the checkout moved names the wrong commit

The BVM20 bench's `record_env.sh` writes the source commit and fixture tree
of the checkout it runs from. It was run for the Uno R4's final run g a few
hours after the run, from a checkout that had moved on nine commits, and
recorded `commit=b3efb3134ec` for a run built from `326a9202f63`. Nothing
flagged it; it was noticed only by comparing the two boards' records.

**Fix.** The script reads the run's commit from `meta.json` and refuses to
run (exit 1, naming the commit to check out) when HEAD differs. The record was
redone from a clean sparse checkout at the run's commit, which takes seconds.

**What to do.** A tool that records provenance after the fact must check the
provenance it is about to write against what the artefact itself says, and
refuse on a mismatch. Recording "the current state" is only right at the
moment of the run; afterwards it is a guess that looks like evidence.
