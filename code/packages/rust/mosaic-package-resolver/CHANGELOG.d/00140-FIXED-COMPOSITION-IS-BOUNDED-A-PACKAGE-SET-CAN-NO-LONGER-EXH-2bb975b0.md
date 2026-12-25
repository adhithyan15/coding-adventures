### Fixed — composition is bounded: a package set can no longer exhaust stack or memory (#22272)

Inlining `pkg::P::C` call sites had no limit on what it built:
- a chain of 201 packages, each nesting 40 deep, aborted the process with
  a stack overflow (CWE-674);
- a 30-level diamond, each component mounting the next twice, ran out of
  memory (CWE-400, CWE-776-style expansion).
Both now return `BudgetExceeded`, in 8 ms and 1.2 s (release).

- **`ResolveBudget`**: `max_depth` 64, `max_nodes` 100,000 and
  `max_components` 1,024 by default. Override per resolver with
  `LayoutPackageResolver::with_budget`. Real apps today reach depth 20 and
  435 nodes (UI34 §5.1.1).
- **`LayoutResolveError::BudgetExceeded`** carries a `BudgetExceeded`:
  - the limit and its value;
  - the mount chain that reached it, capped at 16 printed entries;
  - an empty chain when the consumer's own layout is too deep.
  It is returned bare, never inside `Multiple`.
- Both walks are checked:
  - the binding check, which runs first and counts depth, nodes and
    distinct components (each counted once across walks);
  - substitution, which re-checks depth and nodes while it builds.
  As first written this left gaps, so a subtree past a limit could still
  be built. The security review found them; they are closed in the next
  entry.
- **Smaller stack frames.** The recursive walks were split so that the
  large, non-recursive work sits in `#[inline(never)]` helpers
  (`inline_at`, `check_call_site`, `component_scope`). Debug frame sizes:
  - `resolve_node`: from 5,480 B to 1,192 B;
  - `check_tree`: 968 B;
  - `check_component_layout`: 472 B.
- **Why the default is 64.** The HTML emitter, which recurses over the
  composed tree, overflowed a 1 MB debug stack between depth 96 and 128.
  `mosaic-emit-html/tests/resolver_depth_contract.rs` pins the default to
  what that backend survives. Per-backend bounds are #22326.
- **`tests/budget.rs`**:
  - each limit's exact boundary;
  - the issue's chain and diamond;
  - the default depth on a 1 MB thread;
  - the consumer's own layout;
  - a bounded diagnostic;
  - 200 random package graphs against an independent model.
  Seven mutants of the checks are killed:
  - `>` vs `>=` on depth and on nodes;
  - depth + 1;
  - components + 1;
  - no depth guard in the binding check (stack abort);
  - no node count (memory);
  - depth not threaded through the walk.

