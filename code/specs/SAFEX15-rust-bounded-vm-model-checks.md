# SAFEX15 — Bounded model checks for the checked Rust regex VM

**Status:** proposed test contract for #21156. This spec covers a finite test
domain for SafeX04's existing checked boolean VM. It does not add an engine
feature, source receipt, public program constructor, or general runtime proof.

## 1. Scope and assurance boundary

The tests compare execution of three compiler-emitted checked programs against
a small independent Boolean NFA model. The claim is limited to those exact
program graphs, short ASCII inputs, and `FullMatch`/`Search` operations. The
model reads the already compiled instruction graph, so it does not validate
the parser/compiler or establish source-regex semantics. It is algorithmically
independent of the VM closure walk, but shares the same graph representation and
the documented Boolean transition meaning.

This finite model check is not evidence about arbitrary `Program` values, every
SafeX04 pattern, all inputs, captures, priority/extent selection, Unicode,
case folding, classes, assertions, or the full source-language regex inventory.
It does not establish source-to-bytecode correctness, cross-language
equivalence, or a general complexity theorem. Keep the larger source, grammar,
and compiler validation gaps open.

## 2. Private program invariants

`Program` and `Inst` are private to the regex-engine crate and the program
module is not re-exported. `CheckedPattern` owns a private `Program`; there is
no public conversion from a caller-constructed instruction graph. Checked
programs are produced by `ast::parse_checked` followed by
`program::compile_checked`. The compiler emits an initial `Save(0)`, the AST
instructions, `Save(1)`, and a terminal `Match`. `Char`, `Any`, and `Class`
instructions fall through to `pc + 1`; `Split` and `Jmp` contain patched
instruction indices. The runtime enters at pc 0.

The test-only graph builder MUST use the checked parser/compiler path and MUST
assert the expected instruction count and graph shape for each fixture. Do not
construct malformed instruction vectors and treat an index panic as a checked
runtime defect: the current runtime assumes compiler-valid branch targets and
fall-through PCs. Any later general program verifier is separate work.

`FullMatch` seeds only the entry at scalar position zero and accepts `Match`
only at EOF. `Search` seeds the entry at every scalar boundary, including EOF,
and accepts at any boundary. `anchored_start` suppresses later seeds for
start-anchored programs. The finite fixtures are unanchored and contain no
assertions, so `anchored_start` is false and the oracle does not exercise
assertion evaluation. Separate SAFEX04 tests retain responsibility for anchors.

## 3. Exact finite domain

Compile exactly these source patterns under finite `CompileLimits`:

| Pattern | Purpose | Expected instruction count |
| --- | --- | ---: |
| empty string | Epsilon-only program; initial/EOF acceptance | 3 |
| `a|a` | Split fan-out and two paths converging on a deduplicated state | 7 |
| `(?:a?)*b` | Nullable-repeat epsilon cycle with a consuming exit | 8 |

The counts include the two overall `Save` instructions and terminal `Match`.
The test MUST assert counts and the bounded expected instruction forms so a
compiler-shape change cannot silently enlarge the domain. In particular, the
nullable-repeat fixture must retain a reachable epsilon cycle emitted by the
checked compiler; it must not be replaced by a lookalike graph assembled by a
test-only raw-program constructor.

Enumerate every string over `{a, b}` with scalar length from zero through three.
That is `1 + 2 + 4 + 8 = 15` strings. Cross the 15 strings with three programs
and both modes, for exactly `3 × 15 × 2 = 90` graph/input/mode tuples. At most
18 program counters and four scalar positions occur across a fixture run, so
the product-state universe is at most `(3 + 7 + 8) × 4 = 72` PC/position
pairs. Every model and VM run uses finite input, decode, work, live-state, and
workspace limits; no random, stress, or unbounded loop input is permitted.

The domain MUST include these named cycle-path controls for
`(?:a?)*b` in `FullMatch` mode:

* `aab` completes with a match after traversing the nullable epsilon cycle;
* `aaa` completes with no match after traversing the cycle and exhausting the
  bounded input.

The fixed short inputs and positive work ceiling make both controls terminate
deterministically. They are not ReDoS stress cases.

## 4. Independent product-state oracle

Implement a test-only Boolean NFA oracle over `(pc, scalar_position)` states.
Its epsilon closure MUST use a least-fixed-point scan over sets/bitsets, not the
VM's explicit stack, generation table, or DFS order:

1. At each input boundary, seed pc 0 once for `FullMatch`. For `Search`, add pc
   0 at every boundary, including EOF.
2. Repeatedly scan every reached PC until a full pass adds no state. `Save` and
   `Jmp` add their single successor; `Split` adds both successors. A consuming
   instruction and `Match` have no epsilon successor. This whole-set iteration
   must terminate at the least fixed point even when the graph has an epsilon
   cycle.
3. If the closure contains `Match`, accept `Search` immediately; accept
   `FullMatch` only when the position is EOF. Otherwise, for a non-EOF scalar,
   move each matching `Char(c)` state to `pc + 1` at the next scalar position.
4. Apply the closure and the same acceptance rule at EOF. A completed exhausted
   scan with no accepting state is `false`.

The oracle MUST deduplicate `(pc, position)` states by set membership. Assert
that every active layer has no repeated PCs and record its peak active-PC count
per layer for the state-bound controls. It must not call `Program::is_match`,
the VM closure helper, or shared work-metering helpers to compute its expected
Boolean result or active-state peak.

For each of the 90 tuples, compare the checked VM's completed Boolean result
with the oracle. The report MUST say the VM executes the three compiler-produced
graphs and that the independent model checks those graph transitions; it MUST
NOT call this a compiler oracle, source oracle, exhaustive language coverage,
or a general SafeX proof.

## 5. Minimal test-only metering seam

The actual `WorkMeter` is private and exposes no count. If needed to establish
exact work boundaries, add only a `#[cfg(test)]` accessor for the number of
units charged by that meter, or an equivalent test-local observation that does
not alter release builds. Place the graph-aware tests inside `program.rs` so
they can inspect private compiled instructions and call the same
`is_match_checked` implementation as `CheckedPattern::is_match`. Do not expose
the accessor publicly, add a production constructor for `Program`, add an
execution-statistics API, or build a reusable instrumentation framework.

The test obtains the charged-unit count from a successful finite run, then
repeats that same input with the count as its exact `max_match_steps` and with
one less. Exact must complete with the same result; one-under must produce
`MatchLimitExceeded`, never `Ok(false)`. Apply this to both named epsilon-cycle
controls. The decode limit and other finite ceilings remain high enough for
the exact run to reach the intended VM work boundary.

For `max_live_threads`, use the independent model's largest active set for a
representative `a|a` execution. The exact peak must complete with the same
Boolean result; one less must produce `MatchStateLimitExceeded`, never
`Ok(false)`. Keep the step/workspace/decode budgets above the observed needs so
this fails at the intended state boundary. This cap is per active list, matching
the current VM contract; do not add the two lists together.

For workspace, use the compiled literal `a` program, whose checked instruction
count is four, and set `max_live_threads` to that count. The current workspace
formula is two seen tables (`2*n*sizeof(u32)`), two active lists with each
capacity capped at `min(n, max_live_threads)` (`2*min(n, max_live_threads)*sizeof(usize)`),
and one stack (`(2*n+1)*sizeof(usize)`).
Set `max_working_memory_bytes` to this exact checked formula and one byte below
it. Equality must run; one below must return `WorkingMemoryLimitExceeded`
before reserve. Compute from `size_of` rather than assuming a 64-bit target.

All limits in these probes must remain finite and sufficient only for their
small fixed inputs. Any proposed negative control should change exactly one
budget so it fails at the corresponding typed error. No test may deliberately
make the epsilon loop unmetered or run a pattern/input outside the finite
domain.

## 6. What exact/one-under tests do not prove

Deriving a limit from `WorkMeter`'s own `used` counter proves the meter's
charge-before-work boundary for the operations that currently call `charge`.
It does **not** prove that every costful operation, loop iteration, branch,
iterator advance, dedup probe, or allocation is charged. The independent
Boolean oracle checks completed answers and active-state sets, not work
completeness. The remaining proof obligation is a structural audit that every
runtime loop and variable-cost operation is either metered or separately
bounded by finite instruction/range/input limits. Keep that proof gap explicit
and open; SAFEX15 does not close it.

The same caution applies to the source fixture: using the checked compiler to
create a valid Program does not validate that compiler against source regex
semantics. This finite test guards the checked VM's behavior on its observed
graphs only. No native matcher, fallback, new runtime feature, or receipt
profile is in scope.
