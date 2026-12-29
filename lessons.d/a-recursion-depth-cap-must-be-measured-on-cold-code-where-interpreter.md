---
category: TypeScript / JavaScript
---

# A recursion depth cap must be measured on cold code, where interpreter frames are largest

`test-bootstrap` caps how deep `toStrictEqual` and matcher comparisons recurse
(`MAX_COMPARE_DEPTH`) and turns a `RangeError` stack overflow into
`ComparisonLimitError`. The cap was 1,000. On macOS arm64 with Node 22 a
`toStrictEqual` comparison of a chain just under the cap (999 levels) threw the
stack-overflow form of the error on every run, so
`tests/strict-equal.test.ts` failed there. Linux CI presumably passed.

What was measured (minimum `--stack-size` for 400 levels, fresh process):

| path                         | stack per level |
|------------------------------|-----------------|
| `toStrictEqual`, objects     | ~1,030 B        |
| `Set` nesting (counts 2)     | ~990 B per unit |
| `toEqual` with a matcher     | ~780 B          |
| `toMatchObject`              | ~680 B          |

V8 gives JavaScript ~984 KB of stack on every 64-bit platform, so 1,000 levels
needed ~1 MB: the cap could not be reached. A warmed-up binary search reported
that 1,000 levels fit, because optimized frames are smaller. The test compares
the deep value once, on cold code, where interpreter frames are largest.

The fix: the cap is now 400 (at most ~412 KB, under half the stack, leaving the
rest for the test runner and user code above the assertion). A regression test
runs each path in a fresh child process with `--stack-size=492` (half the
default) and requires a pass just under the cap and a cap error just over it.
A negative control with a 64 KB stack shows the check sees an overflow.

### What to do differently

- Size a recursion cap by measuring stack per level **in a fresh process, on
  the first call** (`node --stack-size=N`, binary search on N). A measurement
  after warm-up understates the cost.
- Keep the worst path at or below half the default stack, and test that the
  cap fires before the stack does, not only that a value just under it passes.
- Turning `RangeError` into a limit error is fail-closed but hides the bug: the
  documented cap is a lie if the stack runs out first. Test the cap's message
  ("nested more than N levels"), not just that something threw.

See also [[a-recursion-depth-cap-sized-for-an-8-mb-stack-still-overflows]].
