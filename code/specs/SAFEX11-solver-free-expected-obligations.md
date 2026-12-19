# SAFEX11 — Solver-Free Expected WIR Obligations

**Status:** design contract for issue #21186. This specification adds an
expected-obligation construction path for SAFEX08 artifact verification. It
does not add a solver, a source receipt, or a proof of the WIR frontend.

## 1. Purpose and assurance boundary

SAFEX08 verifies an artifact against a caller-supplied expected WIR function,
DIMACS formula, and miter kind. A source-bound consumer needs a way to
reconstruct those expected values from a freshly selected and lowered source
function plus its own claim model, without solving the formula again.

The new path builds the same WIR mismatch miter and CNF as
`Prover::prove_equivalence_with_artifact`, then returns the expected CNF
encoding without invoking `cdcl-sat::Solver`, producing DRAT, or making any
claim that the formula is satisfiable or unsatisfiable. Its result means only
that obligation construction completed.

The expected formula is reconstructed from independently supplied
source/model inputs, but uses the same trusted parser/lowering, symbolic
executor, miter builder, Tseitin encoder, and DIMACS serializer as the
producer. This is input independence, not implementation independence. The
shared encoding algorithm remains in the trust inventory. `drat-check` proves
only that the exact reconstructed formula is UNSAT; it does not establish that
the model is the intended requirement or that lowering preserves Rust
semantics.

## 2. Additive API contract

Factor the current artifact producer's obligation construction into one
private shared path. It performs these operations in order:

1. before validating arguments or invoking caller-supplied code, perform
   bounded global CFG structural admission. Reject an empty function, more than
   4,096 blocks, duplicate block IDs, or any missing `Jump`/`Branch` target in
   any declared block as `Unknown`, including targets in disconnected blocks.
   Then traverse the reachable CFG from its entry and reject a reachable
   `Unreachable`, `Return(None)`, or `Trap`. Branch reachability is
   conservative: both successors count as reachable, regardless of symbolic
   condition values. This CFG preflight has rejection precedence over argument
   errors when both the CFG and inputs are invalid;
2. validate argument arity and detectable WIR input types before invoking the
   specification builder or symbolic execution. Return `Unknown` on mismatch;
3. validate caller-provided symbolic inputs against the current executor AIG:
   every edge in each argument and every byte of the initial symbolic memory
   must refer to a node index below the current AIG node count. Return
   `Unknown` before invoking the specification builder when an edge is out of
   range. This checks index range only; it cannot establish that an in-range
   edge belongs to this AIG or that its input meaning is stable. The caller
   must provide same-AIG edges and keep their meaning stable;
4. invoke the supplied specification builder once with the current AIG,
   arguments, and symbolic memory;
5. execute the supplied WIR function using the existing symbolic executor;
6. require an explicit complete-execution result from that executor. Reject
   every bounded path, incomplete/aborted path, path without a value,
   empty return-path set, or symbolic execution/specification error as
   `Unknown`;
7. form each path's `path_condition AND (implementation_return != model)`;
8. OR the path mismatch edges and classify the result as
   `StructurallyFalse` or `BitBlasted`;
9. encode the mismatch using the existing explicit contradictory CNF for the
   structural-false case or the existing `Tseitin::assert_true` path otherwise;
10. serialize that exact `Cnf` with the existing canonical DIMACS writer.

The pre-callback CFG preflight is a refusal guard, not a proof that the
executor covers every path. The current `Unreachable` execution arm returns no
`PathOutcome`. Therefore the shared artifact builder MUST run the bounded
global structural admission and entry-reachable terminal check before argument
validation or any callback/executor invocation. If the CFG is structurally
invalid or has a reachable `Unreachable`, `Return(None)`, or `Trap`, that CFG
refusal takes precedence over argument arity/type errors. Once the CFG passes,
argument arity and detectable WIR input types are checked before the callback
or executor. Then the symbolic edge-index range is checked recursively across
all argument values and every initial-memory allocation byte before the
callback or executor. Edges must have a node index below the current executor
AIG's node count. This does not identify AIG ownership; same-index foreign
edges remain a caller precondition, as do input size/depth/stability and trusted
callback/construction-cost assumptions. The global check covers every declared
block; the reachable check starts at the first function block, uses a visited
bitmap and queue over block
positions, and examines no more than two outgoing edges per visited block.
Both branch edges count as reachable. Disconnected lowerer-generated blocks
are ignored only for reachable terminal-behavior checks; they still must have
unique IDs and valid edge targets. Conservative refusal of a statically
infeasible branch edge is acceptable. The builder must also retain its
post-execution checks for bounded and incomplete outcomes. This
artifact-specific preflight is the required completeness guard; changing
legacy executor/verdict behavior is outside this slice. No second symbolic
executor may be added. Implementation remains blocked until these preflights
and their regressions are integrated and reviewed.

Expose an additive solver-free entry point with the equivalent shape of:

```rust
pub struct ExpectedEquivalenceObligation {
    pub dimacs: String,
    pub miter_kind: EquivalenceMiterKind,
}

pub enum ExpectedObligationResult {
    Built(ExpectedEquivalenceObligation),
    Unknown(String),
}

Prover::build_expected_equivalence_obligation(
    &mut self,
    function: &Function,
    args: Vec<SymVal>,
    initial_memory: SymMemory,
    spec_builder: impl FnOnce(
        &mut Aig,
        &[SymVal],
        &SymMemory,
    ) -> Result<SymVal, SymbolicError>,
) -> ExpectedObligationResult
```

The names may change before implementation, but these semantics are required:

* `Built` contains the exact DIMACS bytes and miter kind produced by the shared
  construction path. It is not named or documented as a proof or verdict.
* The method never constructs or invokes a SAT solver and never returns
  `Proved`, `Falsified`, or a DRAT artifact.
* `prove_equivalence_with_artifact` calls the same private builder before
  solving and checking. The expected path and producer must not maintain
  separate miter or Tseitin implementations.
* `Unknown` is returned for every refusal and incomplete path, including
  bounded-loop cutoffs. A bounded or no-return path must never disappear from
  the mismatch formula.
* A structurally false miter still returns a `Built` obligation with the
  explicit contradictory CNF and `StructurallyFalse` kind. This is a formula
  classification, not a solver result.

The expected-obligation method returns only formula and miter metadata. The
caller retains the freshly selected WIR function and independently supplied
model identity, and passes that function, returned formula/kind, and the
artifact to `verify_equivalence_artifact`. The expected function, claim,
model, formula, or miter kind must never be inferred from artifact fields.

## 3. Symbolic input ownership and deterministic use

`SymVal` arguments contain AIG edges without an owner/session identifier. The
current API cannot establish that an edge came from the same AIG as the
`Prover`. The API therefore requires the caller to create every symbolic
argument from that `Prover.executor`'s AIG and pass them in the exact
`Function::params` order with widths matching the WIR types. Values created by
another AIG, fabricated edges, wrong arity, or mismatched widths are refused
where detectable; remaining same-index foreign-edge ambiguity is a caller
precondition, not a proved property.

Receipt construction MUST use a fresh `Prover`/`SymbolicExecutor` for each
obligation, create all arguments through that executor, and invoke the builder
once. Reusing a session can retain prior AIG nodes and `input_vars`, change
resource use, or make counterexample bookkeeping depend on call history. A
future owned-input/session API may remove this precondition; SAFEX11 does not
claim to add one.

For equal WIR, argument order, input nodes, and model-builder behavior, the
shared miter walk, Tseitin depth-first traversal, ordered `Cnf` clauses, and
DIMACS writer must produce byte-identical formula text on supported targets.
The caller must pin its own claim/model-builder ID, version, source or
canonical-input digest, and expected return type. Reconstructing with the
same formula encoder is not an independent semantic model review.

## 4. Resource contract and named classifier profile

The generic API is **not** safe-by-construction and has no generic
pre-growth AIG, CNF, or serializer quota. `SymbolicConfig::max_steps`,
`max_paths`, `max_memory_bytes`, `unroll_bound`, and solver conflict budget do
not cap input bit width or work performed by an arbitrary specification
callback. `Aig` grows `Vec` and `HashMap` state; the callback receives
`&mut Aig`; Tseitin grows its node-variable vector and adds three clauses per
AND node; `Cnf` owns a `Vec` per clause; and `write_dimacs` creates a complete
`String`. SAFEX08 byte checks occur after this producer-side serialization.
They cap artifact admission and the producer's later kernel replay, not peak
solver or serialization memory. Do not describe this API as providing a
process memory or execution-time bound.

The named source-receipt candidate is the production `pub(super)` classifier
`scalar_range_relation(value: u32, start: u32, end: u32) -> u8`. Its result
codes are `0` below, `2` above, and `1` inside the closed interval. It tests
below first, so a reversed interval preserves that priority: if both
`value < start` and `value > end` hold, the result is `0`. This profile
supports only this classifier query; it does not certify all range matching
or the whole class-matching operation.

The receipt profile MUST require exactly three symbolic `u32` arguments in
ordered positions `value`, `start`, `end`, created by the fresh executor. Its
reachable WIR control flow is limited to: branch on `value < start` and
return U8 zero on true; on false, branch on `value > end` and return U8 two on
true; otherwise return U8 one. It has no reachable loop, call, memory access,
cast, effect, trap, or additional operation. Lowerer-generated unreachable
blocks are tolerated only when unreachable from the selected function entry.
Symbolic execution must see exactly three complete return paths and no
bounded or no-return path. The function return type is U8, and the query's
expected miter kind is `BitBlasted`.

The separately authored model builder has a pinned source/version identity
and digest. It must not copy the source's nested branch expression. It builds
`below = unsigned_lt(value, start)` and `above = unsigned_gt(value, end)`,
then encodes the U8 result bits as `bit0 = !(below || above)`,
`bit1 = !below && above`, and `bits[2..8] = 0`. This is an independently
specified bit-level model of the below-first result, including reversed
intervals. The receipt binds the model source/digest; neither the source
identity nor the expected result is inferred from the artifact.

Before creating symbolic arguments or invoking either the model callback or
symbolic executor, the source-receipt adapter MUST validate the freshly
lowered function against the exact signature and reachable CFG above, and
validate the pinned model profile ID/version and source digest against the
locally selected model implementation. The signature check includes the
function name and visibility, three parameter names and U32 types in order
(including expected labels), and U8 return type. The CFG check compares
reachable blocks, branch operands and polarity, and U8 return constants; it
refuses every reachable incomplete terminator. A model-profile ID or digest
copied from an artifact or caller-selected closure is insufficient. The
receipt adapter binds the approved model function itself; it does not accept
an arbitrary callback as the classifier model. This check-before-grow rule
applies only to the named profile. The generic callback API remains trusted
and unmetered as described above.

For this exact source and model shape, the current bit-blaster permits a
conservative logical construction bound, not a byte-accurate allocator bound.
Each unsigned comparison at width `w` makes at most `9w` AIG `and` calls in
`add_with_carry`; there are two comparisons in the function and two in the
model. The two model-output gates, up to three U8 return comparisons per
path, equality reductions, path conjunctions, and final three-path OR add at
most 109 more calls. At `w = 32`, there are therefore at most 1,261 AIG `and`
calls and 1,358 AIG nodes including the false node and 96 inputs. Tseitin has
at most 4,076 clauses and 9,508 nonzero literal tokens under the deliberately
loose bounds `3 * 1,358 + 2` and `7 * 1,358 + 2`. With variable numbers at
most 1,358, the current DIMACS writer's output is at most 65,216 bytes: six
bytes per literal token, two bytes per clause terminator, and a 16-byte
maximum header. This bounds logical nodes, clause/token counts, and
serialized formula length only; it is not an allocator or whole-process
memory bound.

The exact probe used the production source helper with three symbolic U32
inputs, the independent bit model above, `max_steps=1000`, `max_paths=16`,
`unroll_bound=16`, `max_memory_bytes=1024`, and a 200,000 solver-conflict
budget. It constructed a `BitBlasted` CNF of 11,857 bytes and a 29-byte DRAT
proof; a formula built through a separate public executor/model/AIG/Tseitin/
DIMACS path matched byte-for-byte, and artifact verification and kernel replay
passed. These are measurements from that source/query run, not general
ceilings or proof about another source version. The source must be reselected,
relowered, and checked against the exact profile before a receipt can be
issued. The conservative bounds apply only after this reachable WIR shape
and fixed model have been validated; they do not extend to the generic
callback API or arbitrary WIR.

These logical and serialized-formula bounds do not bound allocator overhead,
solver data, arbitrary callback execution, or the DRAT proof text. A DRAT
proof's size depends on solver behavior and proof structure; SAFEX11 derives
no conservative proof-size or solver-memory bound. Keep SAFEX08's admitted
artifact byte/record limits, and report producer-side proof/solver peak
resource use as an explicit unproved assumption until a separate bounded
solver/proof-serialization contract exists.

## 5. Source receipt binding

For a source-bound receipt, the caller reconstructs the expected WIR from the
exact bounded source snapshot and selector required by SAFEX09, then rebuilds
the expected formula from the pinned model inputs. The receipt identity must
include at least:

* SAFEX09's exact frame/file/function/span/source-slice identity and the
  canonical lowered WIR digest;
* the claim ID/version and independently authored model-builder ID/version
  and source or canonical-input digest;
* the expected DIMACS digest and miter kind returned by this builder; and
* the SAFEX08 obligation identity and retained artifact/kernel result.

The receipt must state that the shared source frontend, lowering, symbolic
executor, miter builder, Tseitin encoder, and model-builder semantics are
trusted assumptions. The obligation builder does not make those components
independent merely because the formula is reconstructed on a fresh session.
The source-to-WIR semantic gap and production-linkage gap remain exactly as
specified by SAFEX09.

## 6. Required controls before implementation acceptance

Tests for the implementation must show:

* the solver-free path calls no solver and emits no proof result;
* its result matches byte-for-byte the formula and miter kind produced by the
  artifact producer for the same fresh inputs;
* repeated fresh sessions with the same inputs produce deterministic formula
  bytes, while a changed source function or pinned model changes/rejects the
  receipt obligation;
* wrong argument count, order, widths, or unsupported WIR/profile shape
  refuses before a receipt can be issued;
* missing return, empty return paths, solver-independent execution errors,
  and loop cutoff remain `Unknown`;
* a reachable `Unreachable` sibling beside a returning path remains `Unknown`,
  even though the old executor omits that path; both expected-obligation and
  artifact-producing APIs share this pre-callback CFG refusal, and tests show
  the supplied callback is not invoked;
* the preflight accepts disconnected dead blocks but refuses a reachable
  missing target, duplicate block IDs, `Trap`, `Return(None)`, and a
  4,097-block function before invoking the callback; a syntactically
  reachable constant-false branch may be refused;
* structural-false obligations stay marked separately from bit-blasted ones;
* the named classifier profile reaches its stated AIG/CNF/DIMACS ceilings at
  accepted bounds, and a one-over profile shape is refused;
* the named classifier's reconstructed query is `BitBlasted`, not the
  structural-false special case; and
* a signature, reachable CFG, parameter-label, model ID/version, or model
  source-digest mismatch is refused before creating symbolic arguments,
  invoking the model callback, or growing the AIG/CNF; and
* a caller cannot pass artifact-owned function/CNF/model fields as the sole
  expected inputs and label that as independent reconstruction.

The generic API's unmetered callback/AIG growth is documented as a trust and
scope limit, not marked as a passing resource bound. A separate API/security
slice is required before claiming generic pre-growth circuit, solver, or
producer-serialization quotas.
