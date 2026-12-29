---
category: BUILD files & dependency management
---

# Python package builds must own their test-tool environment

Declaring `python/test-bootstrap` makes the build planner schedule its package,
but its prepared `.venv` belongs to that package and is not exported to its
consumers. A consumer that calls ambient `python3` can still receive a pytest
without `pytest-cov`, even after the prerequisite builds successfully.

When a Python package BUILD uses pytest plugins or Ruff, provision that
package's own `.venv` and invoke commands through `uv run --no-project`. Keep
`python/test-bootstrap` declared when the package imports it, and keep all
first-party source directories on `PYTHONPATH`. This makes tool availability
explicit without borrowing a sibling package's mutable environment or falling
back to ambient Python.
