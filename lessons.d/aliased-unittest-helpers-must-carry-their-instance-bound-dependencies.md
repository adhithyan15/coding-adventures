---
category: CI & GitHub Actions
---

# Aliased unittest helpers must carry their instance-bound dependencies

Copying a `unittest.TestCase` method onto another test class does not copy the
other methods it calls. The borrowed method binds `self` to the receiving class,
so an aliased `plan()` that calls `self.run_matrix()` fails unless that helper
is also available there. Keep the existing assertions and either expose the
required helper on the receiving class or extract a shared helper without
inheriting an unrelated suite of test methods.
