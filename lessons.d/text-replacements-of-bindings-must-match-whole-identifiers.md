---
category: Python
---

# Text replacements of bindings must match whole identifiers

Replacing a binding with plain substring substitution can also change a longer
identifier that ends with the same name. A path edit intended for `OUTPUT_ROOT`
can silently affect `PRIOR_OUTPUT_ROOT`, disconnecting the evidence used to
validate reuse. Match the complete assignment or edit the syntax tree, assert
the expected number of replacements, and inspect every resulting binding.
Run a metadata-only preflight that exercises the real validation path before
starting expensive work. Preserve failed drafts and correct them additively.
