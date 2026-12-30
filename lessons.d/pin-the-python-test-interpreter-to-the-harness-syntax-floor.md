---
category: Python
---

# Pin the Python test interpreter to the harness syntax floor

The Neural VM stress runtime supports Python 3.10, while its test-bootstrap
harness uses Python 3.12 type-parameter syntax. The default Python 3.10
interpreter failed before coverage could import the tests. A successful run in
an explicitly selected Python 3.12 environment did not establish that the
default BUILD command selected that environment.

Select the harness's Python version in both BUILD fronts and distinguish the
development test interpreter from the runtime minimum in the README.
