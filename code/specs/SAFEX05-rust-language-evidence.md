# SafeX Rust language evidence: independent finite model and conformance miter

## Status and scope

This document specifies the first local language-evidence slice for SafeX
([SAFEX00](SAFEX00-checked-pattern-language.md), issues #21154 and #21155).
It is not a security certification, an all-input proof, a release approval, or
a claim that the current `regex-engine` conforms. The intended implementation
scope is the Rust boolean profile and only the SafeX constructs that both the
final SAFEX00 catalogue and the checked Rust API mark supported. The current
test has no checked-API call. Captures, iteration, replacement, callbacks,
other consumers and non-Rust lanes remain outside it.

The evidence has two deliberately separate parts:

1. A small denotational reference evaluator over an explicitly declared finite
   AST subset. It does not call the production parser, AST, compiler, Pike VM,
   or any host regex engine.
2. A test-only miter that renders each reference AST as SafeX source, compiles
   it through the public checked API, and compares `FullMatch` and `Search`
   results over the same finite input set. Each AST is one compile attempt even
   when distinct AST values render to the same source; no distinct-source
   cardinality is assumed. Any compile error, match error, or result mismatch
   fails the test.

The reference evaluator is the expected-value oracle. The production compiler
and matcher are the subject under test in the miter. Sharing a parser or AST
between them would destroy that independence and is prohibited.

## Normative subset and omissions

The test module names every construct by the stable ID in SAFEX00's
accepted/rejected catalogue. Under the current catalogue draft, the intended
model subset is:

| SafeX construct ID | Finite model evidence |
|---|---|
| `SFX-LIT-001` | Literal scalars from the declared representative alphabet |
| `SFX-STR-001` | Concatenation |
| `SFX-ALT-001` | Ordered alternation, for boolean existence semantics |
| `SFX-GRP-001`, `SFX-GRP-002` | Structural grouping forms, if both compile to the same boolean denotation |
| `SFX-CLS-001` | Partial model of one explicit scalar range and its complement, checked over the finite representative alphabet |
| `SFX-DOT-001` | Dot with the declared LF behavior |
| `SFX-REP-001`, `SFX-REP-002` | Selected finite repetitions and star, including nullable children |
| `SFX-ANC-001` | Start/end assertions over the finite input domain |

`SFX-LIT-001` covers the seven literal scalars in the representative alphabet;
`SFX-STR-001` covers concatenation; the empty AST is an internal model atom
with no independent source construct ID. `SFX-ALT-001` covers ordered
alternation and empty branches; `SFX-GRP-001/002` cover both structural
grouping spellings; `SFX-CLS-001` covers one finite interval and its complement
only (not classes containing multiple members or ranges); `SFX-DOT-001`
excludes LF; `SFX-REP-001` covers greedy
`?`, `*`, `+`; `SFX-REP-002` covers `{m}`, `{m,n}`, `{m,}`; and
`SFX-ANC-001` covers `^/$`. Input and AST bounds mean the finite miter covers
only selected instances of each class, not the entire construct domain. The
rejection class `SFX-REJ-004` (shorthand classes, Unicode properties, word
boundaries and inline flags) is not a reference-model construct; its checked
checker corpus tests are separate from the model miter. The enumerator and tests
record exact per-ID AST and source-emission counts; they do not infer grammar
coverage from source line coverage.

The following are explicitly outside the first finite oracle unless a later
revision adds a separately specified denotation and domain: Unicode property
tables over all scalars, full Unicode simple case folding, word-boundary
semantics, lazy/greedy match-priority details (boolean existence does not need
priority), captures and offsets, malformed UTF-8 byte input, and any rejected
construct. A test over a few representative Unicode scalars is boundary
evidence only; it is not exhaustive Unicode evidence. Rejected-construct
catalogue tests are separate parser/API tests and are not counted as oracle
miter cases.

The model IDs and forms follow the current SAFEX00 profile. The miter exercises
the generated source forms through the checked API over this finite subset only.
The explicit corpus below separately pins selected positive and negative
checker cases; neither corpus examples nor finite enumeration replace the full
profile acceptance/rejection contract in SAFEX00.

## Reference denotation

The reference AST is test-only data with constructors that mirror the chosen
subset but not the production AST representation. The evaluator maps an AST
and a scalar sequence to a set of reachable scalar positions. Concatenation
composes endpoint sets; alternation unions them; finite repetition composes
the child relation the declared number of times. Unbounded repetition computes
a least fixed point over the finite set of input positions. Each iteration
must add at least one previously unseen position or terminate; a work counter
and a bound of `input_scalar_count + 1` strict growth rounds make termination
observable. Empty and nullable children are covered directly.

`FullMatch` succeeds exactly when the AST reaches the input's terminal
position from position zero, with the pattern-level start/end assertions
evaluated at their specified positions. `Search` succeeds when any valid
start position reaches any valid end position while honoring assertions.
Boolean matching intentionally does not decide which successful extent wins.
Every reference evaluation returns both its boolean and deterministic model
work count; the latter is for harness accounting, not a production cost claim.

## Declared finite domains

The initial finite domain is fixed as follows: alphabet
`{a, b, LF, 0, _, U+00E9, U+1F600}`, all scalar strings of length zero through
two, and every unique typed AST of constructor cost at most three. Atoms have
cost one and include empty, each of the seven alphabet literals, positive and
negated `[ab]`, dot, `^`, and `$`. Grouping and repetition add one constructor
cost. Repetition parameters range over `?`, `*`, `+`, exact bounds 0/1/2,
bounded pairs `0<=m<=n<=2`, and open upper bounds with lower bounds 0/1/2.
Sequence and alternation add one constructor cost to the sum of child costs.
This includes nested nullable repetitions. The input domain represents
selected literal, LF, ASCII class, and multibyte cases only. It is not a
quotient proof for all Unicode classes or all SafeX inputs.

The AST grammar, constructor cost, input alphabet, and maximum lengths are
private constants in the test support module (`MAX_AST_COST = 3`,
`MAX_INPUT_LEN = 2`). The enumerator exposes no caller-selected bound, so it
cannot be asked to build an unreviewed `7^n` input set or overflow a
`max_cost + 1` allocation. The finite result counts are asserted in tests.
Construct-ID coverage counts are also asserted per ID; each is the number of
unique typed ASTs containing that construct, and the same number of source
emission attempts is made for that ID. These counters are local test
assertions, not an emitted report receipt. The miter asserts separately that
the production matcher completed every finite row.

The current generator yields 13 cost-one ASTs, 221 cost-two ASTs, and 4,095
cost-three ASTs (4,329 total); 4,329 AST source-render/compile attempts; 57
inputs; 246,753 AST/input pairs; and 493,506 model evaluations and production
comparisons across the two boolean modes. Distinct ASTs may produce identical
source, and the test does not require source rendering to be injective. The
test pins the domain counts and per-ID counts: ALT 169, ANC 710, CLS
710, DOT 357, capturing groups 442, noncapturing groups 442, LIT 2,415,
REP-001 1,248, REP-002 3,588, and STR 169. An AST may count under several
IDs; each ID count is the number of unique ASTs containing it, and one source
emission attempt is made for every such AST. Tests visit every model
pair/mode. These are bounded-domain counts, not all-pattern or all-input
counts.

Any random generation, differential sample, corpus replay, or tests beyond
this exact finite Cartesian product are separately reported as sampled or
example evidence. None may increase the bounded-model count. The current run
has no production comparison count.

## Source and binding discipline

For each miter row, generate source from the test-only reference AST, compile
through the public SafeX checked compile API, and call its checked boolean API.
The generated source must be the only route from an AST case to the production
matcher; direct construction of a production program is forbidden. Give each
AST/input/mode row a stable identity derived from the model-AST encoding, source
bytes, input scalar sequence, and mode. Source digests aid replay but do not
prove that the compiler faithfully implements the language. Compile each AST
once, then reuse its checked value for all input/mode rows. Distinct ASTs that
render to the same source are still separately compiled and compared against
their own denotation; equal-source cases are not assumed distinct, and only a
semantic disagreement is a failure. Use finite limits that admit all declared
sources and rows; any typed exhaustion is a test failure, not a skip.

## Checker corpus

In addition to the generated miter, pin a small example corpus against the
public checked compiler. Accepted examples are keyed to SAFEX00 IDs and exercise
at least one ordinary case per accepted ID: `SFX-LIT-001` (`a` and raw LF),
`SFX-STR-001` (`ab`), `SFX-ALT-001` (`a|`), `SFX-GRP-001` (`(a)`),
`SFX-GRP-002` (`(?:a)`), `SFX-CLS-001` (`[a-b]`, `[^a-b]`, and the standalone escaped singleton
`[\-]`; escaped class items are not range endpoints), `SFX-DOT-001` (`.`), `SFX-REP-001` (`a?`, `a*`, `a+`),
`SFX-REP-002` (`a{1}`, `a{0,2}`, `a{1,}`), and `SFX-ANC-001` (`^a$`).
Acceptance checks compilation and a representative expected boolean case.

Rejected examples pin these SAFEX00 categories: `SFX-REJ-001` backreference,
`SFX-REJ-002` lookaround, `SFX-REJ-003` recursive/conditional/code/atomic or
possessive syntax, `SFX-REJ-004` shorthand/property/boundary/flag or unknown
escape (including escaped punctuation outside the explicit escape set),
`SFX-REJ-005` malformed class/repetition syntax (including raw class
metacharacters in the wrong position, unescaped closing delimiters, and
malformed braces). `SFX-REJ-003` also includes a possessive suffix example. Assert the current
public error variants (`Unsupported` versus `InvalidPattern`) where the checker
currently distinguishes them, without inventing stable diagnostic IDs or span
contracts; those remain #21175. This small corpus is example evidence, not a
replacement for the full accepted/rejected grammar or the finite miter.

The first slice uses an ordinary Rust integration test rather than claiming
Warrant-derived evidence. VER04l explicitly states that Warrant v0/v1 have no
`Text` or `Char`, and its v2 text slice is specified but unimplemented. Warrant
cannot currently express this SafeX scalar-string model without a lossy or
manually encoded finite surrogate. A future Warrant adapter may bind a fixed
finite code representation, but that would establish evidence only for that
encoding and domain, not arbitrary SafeX text. No assurance-report row,
`exhaustive` release rung, or source-proof label is emitted by this work.

The test checks the independent reference model over the declared finite domain
and compares it to the production checked API for every declared row. A passing
miter establishes agreement only for this bounded domain; full grammar,
arbitrary Unicode semantics, metering soundness, and all-input claims require
separate gates and a trustworthy source-to-semantics argument.

## Negative controls

The oracle is tested independently with deliberately wrong candidate
semantics: invert the boolean result, drop the final scalar, make alternation
intersection, and truncate repetition at a smaller bound. Each mutant must
disagree with at least one required case; the harness fails if any mutant
escapes. Also test nullable repetition termination and ensure the reference
work counter cannot wrap. These controls test the harness's ability to detect
representative semantic faults; they are not a proof that every possible
fault is detectable.

## Implementation path and commands

The reference evaluator and enumerator belong in test support, separate from
production modules. The planned miter belongs in a dedicated
`tests/safex_language_conformance.rs`; the current target runs only the
reference model. The Rust package gate is run from
`code/packages/rust` with `cargo test --locked -p regex-engine` (plus the
repository BUILD command after it is updated to include the new target).
Generated artifacts, if any, must be regenerated and checked by the BUILD
path. Exact local case counts, command output, commit, and omitted constructs
are recorded in the handoff; an unavailable checked API blocks only the
production miter, not the independent oracle tests.

## Acceptance criteria

- The test-only denotation is independently expressed and has no production
  parser/compiler/matcher dependency.
- The finite AST and input domains, bounds, IDs, counters, and omissions are
  pinned and reviewed; no random cases are counted as exhaustive.
- The reference model passes its own unit tests, including nullable fixed-point
  termination, and each semantic mutant is detected.
- Every generated AST source compiles once through the public checked API;
  every declared AST/input/mode row returns `Ok` and agrees with the oracle.
  Compile/runtime errors and limit exhaustion fail the gate, never skip it.
- The checker corpus pins selected accepted/rejected examples by SAFEX00 ID;
  diagnostic IDs/spans remain governed by #21175.
- The final evidence states a bounded-domain result only; no report or release
  tier is promoted by this slice.
