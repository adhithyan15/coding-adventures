---
category: Testing & coverage
---

# Native rerun bundles must stop on failed lint

A private native rerun bundle preserved prior frames, ran Ruff, then launched
the fixed suite without `set -e`. Ruff found an unbound loop-local catalog list
in the staging closure, but the shell still started the suite. The synchronous
staging call used the intended list; that does not excuse a failed prerequisite
or make the shell's final exit a passing lint result.

Bind the current list explicitly in the closure, rerun focused lint/tests, and
guard every sequential native bundle with `set -e`. Keep any already-started
run's evidence separate and make final evidence claims only after the corrected
prerequisites and final owner have completed. Do not hide the failure behind a
later successful native command or relax the catalog guard.
