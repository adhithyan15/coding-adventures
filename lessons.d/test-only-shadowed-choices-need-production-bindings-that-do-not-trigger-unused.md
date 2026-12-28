---
category: Rust
---

# Test-only shadowed choices need production bindings that do not trigger unused-variable warnings

The first P0c test build warned because a sound Boolean choice was shadowed
unconditionally by a cfg(test) fault choice. The production value was therefore
unused in the test compilation, even though it was needed by the shipping build.

Use an intentionally underscored owned choice when its production binding is
replaced in test builds, or include the original binding in the test expression.
Check both test and non-test compilation under warnings-as-errors.
