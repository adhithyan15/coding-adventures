---
category: Testing & coverage
---

# Kotlin test functions need explicit imports when only assertions are qualified

Using fully-qualified `kotlin.test.assertFailsWith` at some call sites does not
put `assertFailsWith` in scope for other calls. Add the explicit import when
using the unqualified helper, or qualify every call consistently; otherwise
`compileTestKotlin` fails before any tests run.
