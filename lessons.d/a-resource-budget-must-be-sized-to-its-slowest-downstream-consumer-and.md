---
category: Security boundaries
---

# A resource budget must be sized to its slowest downstream consumer, and checked there

`mosaic-package-resolver` inlines `pkg::P::C` call sites. Nothing bounded
what that built:
- a 201-package chain aborted on stack overflow;
- a 30-level diamond ran out of memory (#22272).

The first fix capped composed depth at 128. That depth was measured
against the *resolver's* own recursion, after its frames were split to
about 1.2 KB per level. The resolver survived 128 easily on a 1 MB stack.

The resolver's output is not the end of the pipeline, though.
`mosaic-emit-html` recurses over the same composed tree with debug frames
of 8–10 KB per level. On a 1 MB stack (the Windows main thread) it
overflowed between depth 96 and 128. A budget that protected the resolver
still let a hostile package set crash the very next stage. The default
became 64.

**The rule:** a limit that guards against hostile input is a promise to
everything that consumes the bounded output, not only to the code that
enforces it. Size it to the weakest consumer. Pin that promise with a test
*in the consumer*: `mosaic-emit-html/tests/resolver_depth_contract.rs`
emits a tree at exactly `ResolveBudget::DEFAULT.max_depth` on a 1 MB
thread. A mutation of the default to 128 makes that test overflow, so the
contract cannot drift silently.

**Measuring frames, not guessing them.** Stack use per level is a
debug-build number; release inlining hides it. Measure it this way:
1. Run `cargo rustc --lib -- --emit asm`.
2. Read the `subq $N, %rsp` in each recursive function's prologue. With v0
   mangling, the symbols start `_R`.
3. Large frames call `__rust_probestack`: the frame size then shows as 4096
   plus a second `sub`.

Then shrink the recursive frame. Move the big, non-recursive work (error
construction, `format!`, cloned scopes) into `#[inline(never)]` helpers,
so it lives in a frame that is popped before the next level recurses. In
this resolver:
- `resolve_node` went from 5,480 B to 1,192 B;
- `check_tree` went to 968 B.

**Testing a budget:** check each limit at `max` (passes) and `max + 1`
(fails). Run on a thread with the stack size you promise. Compare random
inputs against an independent model of the quantity being bounded. Then
mutate each check, `>=` for `>`, a dropped guard, a counter not threaded
through. Run mutants that remove a guard under `ulimit -v` and `timeout`,
because the mutant *is* the runaway the budget exists to stop.
