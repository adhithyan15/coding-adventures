---
category: CI & GitHub Actions
---

# Aliased unittest helpers must carry their instance-bound dependencies

Copying a `unittest.TestCase` method onto another test class does not copy the
other methods it calls. The borrowed method binds `self` to the receiving class,
so every class that aliases a `plan()` calling `self.run_matrix()` must also
expose `run_matrix`. Audit all borrowers when the helper contract changes; one
passing platform-specific test does not prove the other planner fixtures are
fixed. Keep the existing assertions and either expose the required helper on
each receiving class or extract a shared helper without inheriting an unrelated
suite of test methods.
