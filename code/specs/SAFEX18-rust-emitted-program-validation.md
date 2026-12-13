# SAFEX18: Rust checked emitted-program validation

## Status and scope

This is a spec-only checkpoint for independent review. Implementation is not
authorized by this document alone.

This specification adds a checked-only validation boundary after the Rust
SafeX compiler emits its private VM program and before `CheckedPattern` can be
constructed. It is a local compiler-integrity check. It does not validate that
the program preserves the parsed source's meaning, qualify the whole Rust
engine, or add a public program loader.

The source audit at reviewed adopter commit
`6390d4a430cfbfea21a7ba2018775bf67894b57c` found that
`program::compile_checked` precomputes instruction and work bounds and then
calls the shared emitter (`program.rs:110-143`); `CheckedPattern::compile`
wraps the returned `Program` directly (`checked.rs:366-391`). Checked VM paths
index instruction PCs and the `seen[pc]` table directly
(`checked/runtime.rs:1150-1172`). The source does not expose raw-program
injection, and this audit found no source-input exploit. The proposed validator
is an additional defense against an emitter or construction regression.

The validator is private, checked-only, allocation-free, non-mutating, and
bounded by the emitted program's size. Legacy `Regex` and `RegexBuilder`
compilation and matching retain their current behavior. No matching error or
unsupported-source behavior changes.

## Construction sequence

Checked compilation performs the following sequence:

1. Parse and preflight the source under the existing checked limits.
2. Compute the emitted instruction count `I`, the class-range-entry count `R`
   after repetition expansion, the range-summary AST visit count `A`, existing
   emitter work, and validator work using checked arithmetic.
3. Reject if any existing configured limit is exceeded. Validator cost is
   included in `CompileLimits::max_compile_steps`; it is not a new budget.
4. Emit the private program.
5. Run the no-allocation validator over the emitted `Program`.
6. Construct and return `CheckedPattern` only if validation succeeds.

The private `CheckedPattern` field remains the only way to obtain a checked
pattern. No public constructor, conversion, deserializer, raw bytecode API, or
fallback to the legacy engine is added.

## Work and allocation contract

Let `I` be the actual preflighted emitted instruction count, including the
three outer wrapper instructions. Let `R` be the number of `ClassRange` entries
in the emitted program, including all copies made by repetition expansion. Let
`A` be the number of checked AST nodes visited by the single range-summary
preflight pass. That pass visits each node exactly once, including children
under a zero-copy `{0}` repetition, even when those children contribute no
emitted ranges. It computes both `R` and `A`; it reads class-vector lengths but
does not scan their range entries. A bounded `{m,n}` body contributes `n`
copies to `R`, and an unbounded body contributes `max(1, m)` copies, matching
the current emitter's repeated-body count. The range-summary pass is bounded by
the parser's `max_ast_nodes` and nesting limits.

The validator itself charges exactly `I + R + 1` units: one before inspecting
each instruction, one before each range entry, and one for the fixed
program-header checks. Wrapper checks use already charged instructions. The
Before the range-summary pass, the compiler checks and reserves the known work
floor: existing expansion-aware emitter work plus `I + 1` for instruction and
header validation. The range-summary pass receives only the remaining
`max_compile_steps` allowance, and consumes one unit before visiting each AST
node. After it returns `A` and `R`, the compiler admits the exact total:
existing emitter work plus `A + I + R + 1`; `A` explicitly charges the
additional range-summary AST pass, and `I + R + 1` charges validation. Emission
starts only after this total fits the configured limit, so neither the extra
AST visits nor validator work can be hidden outside `max_compile_steps`. The
existing storage estimate may stay conservative; it is distinct from this
exact validation count. All arithmetic is checked before emission; arithmetic overflow is
`ResourceLimitExceeded(CompileSteps)` with `SFX-LIM-004`. If the combined
emitter work, range-summary visits, and validation work exceed
`max_compile_steps`, the same typed resource error is returned before emission.

The validator itself makes one pass over instructions and one pass over the
range entries contained in `Class` instructions: `O(I + R)` work and `O(1)`
additional storage. It must not clone classes, build a visited-PC set, recurse,
allocate diagnostic strings, or grow a collection. A class-range check is
constant work per range entry. Every addition used to calculate `I`, `R`, `A`,
and the charge is checked; overflow remains the corresponding compile resource
error, never an invariant finding.

The validator receives the preflighted `I` and `R`. Before scanning any
instruction it requires the emitted vector length to equal `I`, rejecting both
short and overlong output. Before scanning each class payload it requires that
the payload's range count fits the remaining expected `R`; after the
instruction pass, the sum of inspected range entries must equal `R`. Any count
mismatch is `CompilerInvariant`, and the validator stops before inspecting
entries beyond the precharged `R` allowance. This keeps the admitted scan bound
valid even when an emitter regression produces a different shape.

## Required program invariants

The validator checks the entire instruction vector, including unreachable
instructions. It accepts valid epsilon cycles and does not require graph
reachability. Checks are based on the actual private `Program`, `Inst`,
`Assertion`, `Class`, and `ClassRange` types.

### Program framing and edges

- The instruction vector has at least three entries.
- Instruction zero is the overall `Save(0)` entry wrapper. The penultimate
  instruction is the overall `Save(1)` exit wrapper. The final instruction is
  `Match`.
- Every `Jmp(target)` has `target < I`.
- Both targets in every `Split(first, second)` are `< I`.
- Every instruction whose behavior falls through (`Char`, `Any`, `Class`,
  `Assert`, or `Save`) has an in-bounds next instruction. `Match` is the only
  opcode without a continuation.
- No instruction is rejected only because it is unreachable. Target checking
  is bounds checking, not control-flow or semantic analysis.

### Save slots and payloads

- `slot_count` is even, at least two, and exactly matches the checked parser's
  expected overall-plus-structural-group slot count, calculated with checked
  arithmetic before emission.
- Every `Save(slot)` has `slot < slot_count`. The wrapper positions and wrapper
  slot numbers above are exact.
- A class has at least one range. Each inclusive range has `start <= end`, and
  ranges are in strictly increasing canonical order: they neither overlap nor
  touch a neighboring range. Rust `char` already guarantees scalar endpoints;
  the validator does not expand ranges into individual scalars.

### Closed checked opcode, assertion, and flag profile

- The validator exhaustively matches the private instruction enum and
  explicitly accepts only checked v0 opcodes. A future legacy-only variant
  must be rejected until it is admitted by a reviewed checked-profile change.
- `Assert` accepts only `StartText` and `EndText`. Word-boundary assertions
  are outside checked v0.
- Checked programs have `case_insensitive == false`, `unicode == true` (the
  checked parser's fixed default; no Unicode shorthand or word predicate is
  enabled by it), and `Any.dot_all == false`.
- The `anchored_start` search hint must equal the independently retained
  checked-AST-derived expected hint supplied to validation. It is a search
  optimization with semantic impact, so a mismatch is an invariant failure.
- Other Boolean storage fields have only their declared Rust `bool` values;
  there is no bitfield or open-ended flag set.

## Failure category and diagnostic

Add the stable diagnostic ID `SFX-INT-001` (`CompilerInvariant`). Add a distinct
`CompileError::CompilerInvariant { diagnostic_id: DiagnosticId }` variant with
no `String`, source span, or source-derived text. Its display is a fixed short
message. It is not `InvalidPattern`, `Unsupported`, or
`ResourceLimitExceeded`, because the source has already passed checked parsing
and the failure describes an internal compiler product. It must not be
converted to `NoMatch`, panic, native regex retry, or legacy fallback.

The public `CompileError` enum is exhaustive, so downstream exhaustive matches
need to handle the new variant. The `DiagnosticId` enum gains one stable value;
`diagnostic_id()` returns it and `source_span()` returns `None`. Implementations
must map every private invariant violation to this one stable public category
and ID. Internal test-only or private violation detail may distinguish checks,
but no source bytes or unstable instruction details are required in the public
diagnostic.

## Required tests

Synthetic private `Program` values must exercise each invariant independently
and assert the corresponding internal validator rejection before any
`CheckedPattern` is returned. Cover: too-short and malformed outer wrappers;
out-of-range `Jmp`, first and second `Split` targets; a fallthrough opcode at
the end; malformed slot count and out-of-range `Save`; empty, descending,
unsorted, overlapping, and touching class ranges; excluded word-boundary
assertions; case-insensitive, wrong Unicode-profile, dot-all, and mismatched
anchored-start flags; and invalid instructions in unreachable code. Include a
valid epsilon cycle and valid empty/body programs to show that cycles and
unreachable-but-well-formed instructions are allowed.

Also test instruction-count mismatches in both directions, a class payload
whose range count exceeds the remaining `R` before its entries are scanned,
and a final aggregate range count below expected `R`.

Pin the exact compile-step boundary with and without class ranges: existing
emitter work plus `A + I + R + 1` is accepted at the exact configured maximum
and returns `ResourceLimitExceeded(CompileSteps)` one unit below it. Include a
zero-copy repetition such as `a{0}` to prove `A` still counts its AST child
when `R` is zero. Assert that
the public invariant error has ID `SFX-INT-001`, no source span, fixed display
text, and no source-owned allocation.

The integration regressions must compile accepted checked source and exercise
the source/API finite suites, MicroVM/runtime consumer, Unicode scalar suite,
and Mosaic manifest consumer. Existing legacy regex tests must remain
unchanged and pass. Tests demonstrate that the validator rejects synthetic
compiler products; they do not establish source-to-program semantic
equivalence. A source-bound whole-file pin or line-span reference must be
refreshed explicitly if implementation changes the pinned source, then reviewed
against the exact resulting tree. The implementation must not infer a trusted
pin from the bytes it is validating.

## Evidence limits

This layer checks VM program structure and the checked-profile fields listed
above before construction. It does not prove the emitter's regular-language
semantics, prove the VM implementation memory-safe in every environment,
qualify legacy regex users, or close any general Rust, SafeX, or VER gate. The
existing parser, emitter, and runtime still require their separately scoped
tests and independent review.
