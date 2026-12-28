---
category: Rust
---

# A memo keyed without the context its guard depends on bypasses the guard on every hit

**What went wrong.** The VER04y slice 3 machine checker measures each record type once (depth, leaf bits, longest path) and memoises the result by record name. The depth limit (`MAX_FT_DEPTH = 4`) was enforced as an entry guard on the cold walk, which compares the *current level* against the limit. A memo hit returned the cached measure without looking at the level. So a record first measured shallow was accepted when reached again deep: through another field of the same root, or as part of another machine's state. A later pass (`flatten_into`) had its own "can't happen" depth guard, and that guard silently *returned*. The flat layout lost its deepest leaves, and the `refines` completeness check then ran against a truncated state. A refusal became an accept.

Two code reviews and a 26-test suite missed it. Every test either nested one chain (cold cache all the way down) or used a record at a single level. The security review found it by asking "which guard is skipped on a cache hit?".

**Fix.** Check the context-dependent rule on the hit too (`level + info.depth > MAX`). Assert the invariant once more where the measure is consumed (`ft_check`). Make the downstream "unreachable" guard report failure (`flatten_into -> bool`, and `layout_of` refuses), never silently truncate. Add regression tests: the same record used shallow first and deep second (both field orders), and memoised by one declaration and reused deeper by another.

**Do differently.**
- When a value is memoised, list every check made on the cold path. Each one that depends on anything not in the key (level, scope, limits, caller) must be re-checked on the hit, or that context must go into the key.
- A defensive guard in a "can't happen" branch must fail loudly (an error, `false`, or a mismatch check), never return quietly with partial output.
- Hostile-input tests for memoised walks must reuse a memoised item in a second, harder context.
