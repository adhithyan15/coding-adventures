# TW06c — Finite parsed-guard fact binding to the existing Warrant kernel

## Contract and boundary

Acceptance evidence for #20862 and #21125. The conservative production repair
remains unchanged. This is a test-only finite binding, not accepted guard syntax,
a production Warrant proof API, a certificate, generated implementation, source
admission, or release/coverage qualification.

Reuse `twig-refinement-branch-consequence.warrant` byte for byte. Add or edit no
Warrant document, parser, evaluator, generated lane or dependency. Its model
computes `(left_guard and right_guard) or proposed_fact`. For an arbitrary
branch fact, set `left_guard = !branch_taken`, `right_guard = true`, and
`proposed_fact = fact_holds`. This canonical Boolean obligation embedding is
exactly `branch_taken => fact_holds`. These embedded inputs are not asserted
to be the original source's conjunction operands. The original false-AND
counterexample also uses actual source left/right truth as a separate control.

## Exact finite domain and source binding

Parse each complete strict Twig fixture: one function, stable `x` and `y`
formals each annotated `(Int -3 4)`, and one `if` with integer-literal arms.
Assert the parsed form/function, formal names/annotations, guard structure,
operators, variable names, integer values and negation nesting against the
fixture before consuming production facts. Check the full parsed fixture with
the actual public checker. No imports, assignment, rebinding, shadowing or user
predicates occur in this admitted set. Comparisons and `not` resolve to their
standard builtins; this explicit conditional assumption does not certify
arbitrary scope resolvers.

Generate fixtures in this deterministic order:

1. Operators `< <= > >= =`, then variables `x y`, constants `-2..=2`, then
   outer `not` depths 0, 1, 2: 150 atomic fixtures.
2. `(and (< x kx) (< y ky))`, `kx` then `ky` in `-2..=2`, same depths:
   75 mixed-variable fixtures.
3. `(and (>= x k) (< x k+1))`, `k` in `-2..=2`, same depths: 15
   repeated-variable fixtures.
4. Boolean literals `#f`, then `#t`: two fixtures with no facts.

For every one of these 242 fixtures enumerate the full Cartesian product
`x,y in {-3,-2,-1,0,1,2,3}`: 49 environments, 11,858 fixture/environment pairs
and 23,716 branch observations. All admitted thresholds have below/equal/above
values. This excludes i64 extremes and every other source program.

The independent oracle uses host comparisons and Boolean connectives declared
by the fixture, not the production analyzer or its returned facts. Independently
interpret actual returned predicates on the selected variable; handle admitted
range/conjunction forms exactly and fail on an unhandled predicate rather than
assuming it true. Preserve each fact's association with fixture/source/guard,
environment, branch, variable and fact index. Drop no facts or conservative rows.

## Actual Warrant evaluation and accounting

Call the actual public production extraction APIs on the parsed guard for both
branches. Admit, parse and check the unchanged Warrant source; assert exact
model name, parameter names/order and arity, then evaluate that model on every
row. Keep its borrowed AST inside the source/layout owners' lifetime. Inputs
come from the independent branch oracle and independent interpretation of the
actual emitted predicate, never from checker acceptance.

Visit fixture, ascending x, ascending y, true branch then false branch, then
returned fact order. Evaluate implications BEFORE structural/count assertions,
so a wrong emitted fact fails its semantic obligation instead of merely a count.
Correct output has 435 ordered branch/fact records (250 true and 185 false),
21,315 model evaluations, including 7,545 with their branch taken. Assert these
nonzero totals independently. Equality has no projected false complement;
conjunction has no projected false facts; negation swaps independently derived
facts. Empty sets are explicit conservative observations, not complete branch
characterizations.

Additional opaque/effect-barrier and shadowed-builtin fixtures are outside the
admitted semantic domain. Require no projected facts under the matching binding
assumption and actual checker refusal of a refined sink requiring those facts.
Do not evaluate an opaque call as a pretend pure predicate or infer a whole
program guarantee from a formal annotation.

## Checker and negative controls

Use complete parsed programs and `check_program` for safe atomic true/false
narrowing, conjunction-true and nested negation, plus the original mixed-variable
false-AND misuse. Require its bad refined call to refuse with refinement
diagnostics; parse errors or unrelated kind/arity failures do not count.
Keep valid shadowed-builtin and opaque-child refusals separate.

Check all eight Boolean kernel triples against an independent count-based truth
table. For x=-3,y=3 and `(and (< x 0) (< y 0))`, the proposed false-branch fact
`x>=0` must fail the actual Warrant obligation. Wrong branch-input flags and an
in-memory constant-true copy of the model must disagree with that same
independently false obligation. These are model/binding controls, not edits to
the committed Warrant source or production mutants.

Separately introduce a real production false-AND fact fault in an isolated copy
of the reviewed source/test head. The unchanged new semantic binding and actual
checker source control must fail. Retain source, executed test images, tools,
flags, raw logs and owning exits before interpreting diagnostics; restore bytes
exactly and execute affected tests again. Preserve all other verification gates.

## Gates and scope

Run the full affected checker tests/docs and strict all-target Clippy, the new
negative controls, actual production mutation/restoration, and independent
exact-head pre-push review. The existing Warrant document and implementation are
unchanged; this consumer parses/checks/evaluates that exact artifact during
ordinary package tests. Future Warrant document/bindings edits require their
full Warrant/assurance checks, not only this consumer. Hosted CI remains
authoritative after review publication. Do not trim tests or waive bounds.

This finite binding establishes no complete source closure, runtime counter
ownership, independent >95% line AND branch coverage, all guard outcomes,
unbounded proof, new Warrant implementation generation, Miri at another head or
release qualification. Unsupported cases and remaining verification gates stay
explicit.

