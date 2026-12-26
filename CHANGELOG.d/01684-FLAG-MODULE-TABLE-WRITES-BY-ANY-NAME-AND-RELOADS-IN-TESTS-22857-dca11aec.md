### Flag module-table writes by any name, and reloads in tests (#22857)

The monkey-patch policy (CI-S16 PY3) now also flags `sys.modules.__setitem__`,
`__delitem__` and `popitem`, an assignment whose `sys.modules` key holds
brackets, and `importlib.reload` in Python test files.
