---
category: Testing & coverage
---

# Replacing a test block must remove its old closing tail before syntax checks

When replacing a whole test method, an incomplete patch can leave the previous
method's closing lines after the new method. `py_compile` catches the resulting
syntax error before running the suite. Inspect the neighboring method boundary
after a block replacement, then compile the changed Python files before tests.
