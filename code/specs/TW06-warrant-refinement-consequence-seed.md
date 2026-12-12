# TW06 — Warrant refinement consequence seed

## Goal and boundary

Start Twig's Warrant contracts with one executable logical obligation used by
branch narrowing, under #21125 and the Twig refinement work #20996/#20862.
Finishing production refinement checking remains the first runtime priority.
This seed does not replace its admission, source, coverage, Miri or release gates.

For a conjunction guard, let `left_guard` and `right_guard` describe its two
subconditions in one environment, and `proposed_fact` describe a fact proposed
for its false branch in that same environment. The consequence obligation is:

```text
if the conjunction is false, the proposed fact must hold
```

Equivalently, `(left_guard and right_guard) or proposed_fact` must be true.
A sound extractor must satisfy this obligation for every environment admitted
by its declared domain, for every fact it actually emits. An unsupported or
opaque source condition must not be silently promoted into an exact Boolean
model of a source program.

## First executable artifact

Add `twig-refinement-branch-consequence.warrant`: one checked Warrant v1
algorithm-profile Boolean model. Reuse the existing bounded `emit_bool_model`
example backend instead of introducing a second parser or a new emitter.
Generate deterministic native functions in its six supported lanes: Rust, Go,
Python, TypeScript, C and C++. Preserve the Warrant source digest in each file.

The verifier must regenerate and compare the stored artifacts, compile/load
the exact generated functions, and compare their observations with an
independently expressed count-based oracle over all eight Boolean triples.
Missing tools, partial output, compile/runtime errors and stale artifacts fail
verification; no silent skips or passing absent runtimes.

Also execute the functions for a declared 5-by-5 integer witness domain
`{-2,-1,0,1,2}` with threshold 1. Map the two guard values to `x < 1`, `y < 1`
and the proposed left complement to `x >= 1`. Require all 25 observations to
match independently evaluated guard/implication semantics, including the six
counterexamples where `x < 1` and `y >= 1`. This is exhaustive only for those
Boolean inputs and that explicit integer witness set, not all Twig integers.

Compile and run a generated-implementation mutant that replaces the inner
conjunction with disjunction; require the unchanged oracle to reject it.
Replay the restored source. Name this a generated-kernel mutant, not a mutation
or qualification of Twig's production extractor or of the Warrant compiler.

## Integration and later stages

The first artifact is a reusable consequence predicate, not a static fact
extractor, full Twig implementation, production binding or proof certificate.
The next binding must obtain actual facts from the admitted production API,
evaluate the original guard and emitted predicates independently, bind exact
source/ABI identities, and quantify over its explicit finite domain. Preserve
Unknown/refusal, shadowing, integer-domain and effect-stability boundaries.

Expand contracts through range/membership, compound and negated guards,
module/call boundaries and bounded core evaluation. Use small Nib and Oct
source programs to isolate shared backend semantics, with independent
language-specific oracles and an equivalent Twig replay where applicable.
Existing #21114 owns the Nib/intel4004 corpus gap.

The long-term path is Warrant source to working generated Twig implementations
in supported host-language lanes, with independent semantic/equivalence evidence.
Extend existing VER33/ADL facilities in bounded slices. Test-vector generation,
generated test harnesses, generated functions, whole implementations, finite
exhaustion and unbounded proof are distinct milestones; preserve those labels.

## Validation and delivery

Commit this contract before the Warrant source, generated artifacts and verifier.
Run the six-lane verifier, existing emitter regressions and affected package
checks/Clippy, with exact tool/source/output provenance and the negative control.
Review the final source independently before any push. Warehouse locally when
release is blocked; normal current-head CI, merge and publication rules apply.
