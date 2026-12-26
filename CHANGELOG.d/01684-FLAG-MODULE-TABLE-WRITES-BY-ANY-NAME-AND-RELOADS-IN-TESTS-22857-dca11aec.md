### Flag module-table writes by any name, and reloads in tests (#22857)

The monkey-patch policy (CI-S16 PY3) now also flags `sys.modules.__setitem__`,
`__delitem__` and `popitem`, an assignment whose `sys.modules` key holds
brackets, and `importlib.reload` in Python test files.

It also flags `sys.modules |=`, `from sys import modules`, and in tests
the same writes and reloads made through other import names or layouts.
