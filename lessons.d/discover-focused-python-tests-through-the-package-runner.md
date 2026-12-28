---
category: Testing & coverage
---

# Discover focused Python tests through the package runner

Directly invoking a dotted test module failed because this package's `tests/`
directory is a discovery directory, not an importable package. A focused test
that also spawns child interpreters needs the same absolute source roots the
package runner provides; relative `PYTHONPATH` entries resolve from each
child's own working directory and can silently point at the wrong tree. Run a
focused file with `unittest discover -s tests -p '<file>'`, and construct the
child environment from explicitly resolved application and dependency roots.
