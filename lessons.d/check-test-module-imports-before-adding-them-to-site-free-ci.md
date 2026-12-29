---
category: Testing & coverage
---

# Check test module imports before adding them to site-free CI

An extracted curriculum data suite sounds dependency-free but imports NumPy to
check the permutation schedule. A local `python -S` rehearsal caught that import
before release. Keep the complete curriculum suite in its explicitly selected
local numerical environment; only the actual stdlib layout data suite belongs
in the site-free portfolio helper. Do not add numerical CI dependencies or skip
assertions to make an imported test fit the boundary. A sparse native rehearsal
also needs the tracked MYCIN assets present, not only the Python package.
