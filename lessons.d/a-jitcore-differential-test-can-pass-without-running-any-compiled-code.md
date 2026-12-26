---
category: Rust
---

# A JITCore differential test can pass without running any compiled code

`JITCore::execute_with_jit` always interprets the entry function; only a
*called* function runs compiled code. A function holding a `void`-typed op such
as `store_mem` is also not `FullyTyped`, so a single call never compiles it. A
tier-agreement test that put the ops in `main`, or in a callee called once,
passed with the bug present (#22978).

Put the code under test in a callee, set its `type_status` to `FullyTyped`
(or call it past the hot threshold), and revert the fix once to see the test
fail.
