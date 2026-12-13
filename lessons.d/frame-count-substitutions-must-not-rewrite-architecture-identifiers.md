---
category: Testing & coverage
---

# Frame-count substitutions must not rewrite architecture identifiers

A private native coverage runner was adapted from86to94frames using a global
string replacement. That also changed the toolchain's `x86_64` component to
`x94_64`. Strict source/tool admission refused before the first retained frame;
the attempted run supplied no successful native measurement evidence.

Change complete frame-count assertions and report text deliberately, preserving
architecture and pinned resource identifiers. Inspect the exact toolchain
argument before launching a long native run. Preserve the failed log, correct
only the private runner and restart the complete owning pipeline. Do not relax
a path, tool, source or lifecycle admission rule to make an invalid runner pass.
