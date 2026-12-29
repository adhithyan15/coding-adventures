### Reach the depth cap before the native stack

- **Behaviour change:** `MAX_COMPARE_DEPTH` is now 400 levels, down from 1,000. On macOS arm64 (Node 22) a cold `toStrictEqual` level costs about 1 KB of stack, so 1,000 levels needed more than V8's ~984 KB: a value just under the cap threw "nested too deeply, or is cyclic, for the call stack", and `tests/strict-equal.test.ts` failed on every run there. 400 levels cost at most ~412 KB on every comparison path. Values nested deeper than 400 levels now make `toStrictEqual`, matcher comparisons and `toMatchObject` throw `ComparisonLimitError` (with `.not` too); plain `toEqual` without matchers is unchanged.
- The limit on matchers that are direct members of one `Set` or `Map` is now its own constant, `MAX_MATCHER_MEMBERS`, and stays at 1,000.
- New regression test: each comparison path runs in a fresh process (cold code) with half of V8's default stack, and must pass just under the cap and stop at the cap just over it. A negative control with a 64 KB stack shows the check sees an overflow.
- Tests that hard-coded depths of 600 and 1,000 are now written relative to `MAX_COMPARE_DEPTH`.
