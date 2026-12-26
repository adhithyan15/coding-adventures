## Unreleased — runtime substring parity

Runtime string slices now call the existing checked helper when source or bounds cannot fold; reassignment invalidates stale literal lengths.

