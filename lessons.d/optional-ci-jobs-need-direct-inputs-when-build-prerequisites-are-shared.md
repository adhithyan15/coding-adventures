---
category: CI & GitHub Actions
---

# Optional CI jobs need direct inputs when BUILD prerequisites are shared

A C++ graph change inherits `c/iso-harness` in its BUILD prerequisite closure.
NN49 listed that harness as an affected package, so the graph-only diff
selected a six-language neural conformance job even though no neural or
harness input changed. The build-tool package plan correctly kept the harness
prerequisite; only the optional job selector was too broad.

For an optional conformance job, keep direct source, fixture, script, and
workflow paths as its trigger when an affected-package closure includes
widely shared build prerequisites. Test both sides with the production gate
evaluator and normal full-tree plans: an unrelated graph source and BUILD
change must skip the job, while direct neural, matrix, harness, fixture,
registry, and force inputs must select it. Keep BUILD dependency scheduling
separate from the optional job decision.
