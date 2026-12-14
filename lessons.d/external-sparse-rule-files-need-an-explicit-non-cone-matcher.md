---
category: Repo policy / workflow reminders
---

# External sparse rule files need an explicit non-cone matcher

`git sparse-checkout check-rules --rules-file` interprets an external rules
file in cone mode unless `--no-cone` is explicit. An effective worktree setting
of `core.sparseCheckoutCone=false` does not choose the external file's mode.
A successful matcher exit therefore does not prove that a measured closure
uses the intended non-cone basename and prefix rules.

The NN58 fresh-main preparation initially measured 25,714 paths in the wrong
mode. An independent expected-set check exposed omitted repository metadata:
the corrected set contained all 34,440 prior physical source paths plus the
24 actual incoming paths. No product tests or materialization used the smaller
view; its original receipt and the diagnosis were retained separately.

Pass `--no-cone` with `--rules-file` for non-cone measurement, feed actual
NUL-delimited tracked paths, and compare the complete matched set with an
independently derived consumed-input set before allocation. Include actual
incoming package prefixes and global metadata, then measure bytes and inodes.
A count alone cannot establish that the right files are present.
