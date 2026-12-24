# SafeX: checked patterns with explicit resource bounds

## Purpose and claim

SafeX is a proposed checked pattern language for matching text supplied by
users, configuration files, or repository data. Its execution profile is a
regular-language matcher implemented with a Thompson NFA / Pike VM. A checked
pattern must not be sent to an unrestricted backtracking engine when parsing,
compilation, or matching reaches a limit.

The guarantee is deliberately bounded: for a compiled program with weighted
size `P` and input of `N` Unicode scalar values, one boolean search performs
at most `O(P × (N + 1))` metered VM work. `P` includes instructions and the
class-range/predicate work each instruction may perform, as defined below.
The implementation must also enforce finite
caps on source, compilation work, program memory, active match state, captures,
iteration, and output. A Pike VM avoids exponential backtracking; it does not
by itself bound unbounded input, output, compilation, or caller callbacks.

This is a language and contract proposal, not a claim that every existing regex
caller or every current engine API has already been audited or migrated. It
does not establish elimination of all denial-of-service classes or all CWE
findings. A deployment is covered only when it uses the checked parser and
bounded API described here, handles limit errors distinctly, and does not
fallback to another executor.

## Relationship to existing work

Issue [#20783](https://github.com/adhithyan15/coding-adventures/issues/20783)
asks for checked syntax and separately stated resource guarantees.
[Issue #21143](https://github.com/adhithyan15/coding-adventures/issues/21143)
tracks this specification-first SafeX definition. The Rust language-validation
gate coordinates with [issue #21152](https://github.com/adhithyan15/coding-adventures/issues/21152).
[Issue #15845](https://github.com/adhithyan15/coding-adventures/issues/15845)
tracks adoption of the existing Rust `regex-engine` and possible language
bindings. The repository's Rust engine is a candidate execution foundation: it
already uses a Pike VM and supports matching, captures, iterators, and
replacement. Its current source declares a 200,000-instruction compile cap and
a 1,000-capture-group cap. Those facts do not alone establish bounded parser
work, exact heap usage, aggregate iteration cost, or replacement output; those
require explicit contracts and API enforcement before SafeX conformance is
claimed. The current engine's syntax/semantics and the SafeX profile must be
cross-audited before the checked wrapper accepts any construct.

## First executable profile: Rust only

The first proof is deliberately limited to Rust, using the existing
`regex-engine` as a candidate foundation and one real Rust consumer. This stage
proves a checked compile path plus boolean full-match and search operations.
The checker must return a typed compiled value, and that consumer must use the
typed API end to end. Unsupported syntax and resource exhaustion must remain
typed errors at the consumer boundary; there is no native-regex fallback.

Captures, iteration, and replacement are later qualifications. Their API
semantics and separate budgets remain part of the SafeX design, but are not in
the first executable guarantee until each operation has its own metering and
evidence. Python, JavaScript/TypeScript, Ruby, Java, and other-language
bindings or migrations are also gated on the Rust proof. The Rust result is
evidence for that implementation and consumer only; it does not establish
cross-language equivalence or universal safety.

SafeX is not a promise to reproduce Python, JavaScript, Ruby, Java, or Rust
regex APIs. Foreign regex source may remain stored as compiler input or
diagnostic data, but must not be executed as SafeX unless it passes the SafeX
checker. Callers may be rewritten. Patterns requiring non-regular features may
use a narrowly designed scanner or another explicitly bounded algorithm.

## Source form and checked construction

The initial surface has two layers:

1. **SafeX pattern text** is a readable expression, such as
   `^user-[A-Z0-9]{1,12}$`. Runtime text is always parsed by SafeX; it is never
   implicitly interpreted by a host regex library.
2. **CheckedPattern** is the typed value returned only after parsing,
   validation, and budgeted compilation succeed. Matching APIs accept this
   value, not a raw string. A statically written literal may later receive a
   compile-time checker, but that is an optimization over the same grammar and
   limits, not a separate execution path.

This keeps common patterns readable while making the validation boundary
visible in the API. A future typed pattern builder may construct the same
regular AST for generated patterns. It must not broaden the grammar or bypass
resource accounting.

**v1 source language.** [SAFEX20](SAFEX20-readable-pattern-language.md)
specifies SafeX v1. Its readable, word-based source is the language's primary
surface, and the regex-like notation above becomes the v0 compact notation.
Both lower to one checked core under the budgets and failure rules of this
spec. SAFEX20 adds its own construct and diagnostic IDs and budgets, and
relaxes no budget or failure rule here. Its bounded context (`after`/`before`)
and equality (`the same text as`) primitives are the "later profile" this spec
anticipates below: they carry this spec's separate proof requirement, and
their evidence status is in SAFEX21 §12. [SAFEX21](SAFEX21-pattern-vm.md) makes the
engine a separate VM with a pattern IR that several front ends target. It
declares the match policy per front end (SafeX uses leftmost-longest), which
replaces the single leftmost-first rule above for v1 programs only.
[SAFEX23](SAFEX23-snippets-and-modules.md) specifies snippets and modules. Every
v1 guarantee carries the evidence status in SAFEX21 §12.

## Initial accepted profile

The canonical source grammar is UTF-8. Literal Unicode characters represent
one Unicode scalar each; ASCII metacharacters below have grammar meaning. The
first Rust boolean profile accepts exactly this grammar (limits may reject an
otherwise valid source):

```ebnf
pattern         = alternation ;
alternation     = concatenation , { "|" , concatenation } ;
concatenation   = { quantified } ;
quantified      = atom , [ quantifier ] ;
quantifier      = "?" | "*" | "+" | "{" , decimal , [ "," , [ decimal ] ] , "}" ;
atom            = literal | "." | character_class | group | anchor ;
group           = "(" , alternation , ")" | "(?:" , alternation , ")" ;
anchor          = "^" | "$" ;
character_class = "[" , [ "^" ] , class_item , { class_item } , "]" ;
class_item      = class_scalar | class_scalar , "-" , class_scalar | class_escape ;
class_escape    = "\\]" | "\\\\" | "\\-" | "\\^" ;
literal         = scalar | "\\" , escaped_metacharacter ;
decimal         = digit , { digit } ;
digit           = "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" ;
```

Outside a class, `scalar` is any Unicode scalar other than the unescaped
metacharacters `. ^ $ | ? * + { } ( ) [ ] \\` or a surrogate (surrogates are
not Unicode scalar values); `-` is ordinary outside a class.
`escaped_metacharacter` is one of `\\ . ^ $ | ? * + { } ( ) [ ] -`; all other
escapes are rejected unless they are an explicit `class_escape`. In a class,
`class_scalar` is a scalar other than `]`, `\\`, or `-`; `^` is only a negation
marker immediately after `[`, and literal `]`, `\\`, `-`, or initial `^` must
be escaped. A class must have at least one item; ranges are inclusive, require
scalar endpoints in ascending order, and use the Unicode scalar universe.
Negation is the complement within that universe. A repetition bound is parsed
as checked decimal. Every repetition form must satisfy `min <= max_repeat`; a
finite upper bound must also satisfy `max <= max_repeat`, and finite bounds
must satisfy `min <= max`. For `{m,}`, the upper bound is unbounded in the
regular-language sense, but its mandatory minimum `m` is still capped by
`max_repeat`; runtime work is separately limited by the operation budget.
Repetition integers use only ASCII digits U+0030 through U+0039; other
Unicode decimal characters are not digits in this grammar. All repetition
checks happen before compiler expansion.

The first profile is case-sensitive and has no flags, Unicode properties,
shorthand classes, or word-boundary assertions. Dot always excludes LF.
`^` matches input start and `$` matches input end (no implicit before-final-
newline special case). Quantifiers are greedy. Lazy and possessive suffixes
are rejected. Empty alternatives and empty groups are accepted and have the
empty-language-string semantics.

The initial grammar does not contain captures as an observable operation:
parentheses group structurally. If capture syntax is later admitted, the
capture syntax and numbered-group rules are a versioned extension with their
own state budget. In particular, syntax accepted by the current `regex-engine`
is not automatically accepted by SafeX.

Character tests are fixed, pure membership tests over one scalar. A predicate
cannot call user code, inspect arbitrary context, allocate, or perform I/O. A
checker rejects unknown escapes/properties/flags, malformed ranges, reversed
bounds, excessive nesting, excessive repetition bounds, and constructs
outside the profile with a diagnostic that identifies the source span and
reason.

### Closed construct and diagnostic catalog

The checker assigns stable IDs to the following classes so tests, diagnostics,
and evidence manifests refer to the same language boundary:

| ID | Construct | First-profile disposition |
|---|---|---|
| `SFX-LIT-001` | Unicode scalar literal and escaped metacharacter | accept |
| `SFX-STR-001` | Concatenation | accept |
| `SFX-ALT-001` | Ordered alternation, including empty branch | accept |
| `SFX-GRP-001` | Structural capturing-form parentheses (capture output not exposed) | accept |
| `SFX-GRP-002` | Non-capturing group `(?:...)` | accept |
| `SFX-CLS-001` | Positive/negated class, scalar and inclusive range | accept |
| `SFX-DOT-001` | Dot always excludes LF | accept |
| `SFX-REP-001` | Greedy `?`, `*`, `+` | accept subject to limits |
| `SFX-REP-002` | Greedy `{m}`, `{m,n}`, `{m,}` | accept subject to limits |
| `SFX-ANC-001` | `^` at input start and `$` at input end | accept |
| `SFX-REJ-001` | Backreference forms (`\\1`, `\\k<name>`, `(?P=name)`) | reject `UnsupportedConstruct` |
| `SFX-REJ-002` | Lookahead/lookbehind (`(?=...)`, `(?!...)`, `(?<=...)`, `(?<!...)`) | reject `UnsupportedConstruct` |
| `SFX-REJ-003` | Recursive/subroutine groups, conditionals, embedded code, atomic groups, possessive quantifiers | reject `UnsupportedConstruct` |
| `SFX-REJ-004` | Character shorthands/properties, word boundaries, inline flags, and other unknown escapes | reject `UnsupportedConstruct` or `UnknownConstruct` |
| `SFX-REJ-005` | Malformed/descending class range, malformed brace form, invalid bound | reject `InvalidSyntax` |
| `SFX-LIM-001` | Source-size limit | reject `PatternTooLarge` |
| `SFX-LIM-002` | Parser steps, AST nodes, nesting depth | reject `ParseStepLimit`, `AstNodeLimit`, or `NestingLimit` |
| `SFX-LIM-003` | Mandatory repetition minimum and finite maximum | reject `RepetitionLimit` |
| `SFX-LIM-004` | Compiler steps and instruction/program bytes | reject matching compile/program limit |
| `SFX-LIM-005` | Input bytes, decode steps, decoded storage | reject `InputLimit` or `DecodeLimit` |
| `SFX-LIM-006` | Match steps, live threads, and VM workspace bytes | reject `MatchLimit`, `MatchStateLimit`, or `WorkspaceLimit` |

Every rejecting diagnostic contains a stable ID, source byte span, error kind,
and one-sentence explanation. It contains no input contents by default. This
table is closed: adding an accepted construct requires a grammar/profile
revision, denotational rule, budgets, generated positive and negative cases,
and a migration rationale before implementation.

The language must not accept backreferences, recursive subpatterns, conditionals
on captures, lookaround, atomic groups, possessive quantifiers, embedded code,
or any construct that makes matching depend on unbounded prior capture text or
an arbitrary callback. These features are not silently approximated. Some
lookaround is theoretically regular in restricted forms, but SafeX excludes it
from the initial profile to keep the grammar and accounting auditable. A later
profile would need a separate proof, bounded compilation rule, and tests.

## Matching and text semantics

The following denotes the complete intended surface. For the first Rust
profile, only `FullMatch` and `Search` boolean operations are executable;
extent, capture, iteration, replacement, and boundary constructs listed below
remain future qualifications with no current conformance claim.

- The default input model is UTF-8 text decoded as Unicode scalar values.
  Character classes consume exactly one scalar. Byte-oriented entry points
  check `max_input_bytes` before decoding or allocating decoded storage, then
  charge decode work. The first Rust boolean profile consumes a borrowed `&str`
  as a stream: it keeps no `Vec<char>` or byte-offset array, only the current
  scalar/byte position and fixed decoder state. Input already allocated by the
  caller is outside the engine's memory bound; this profile makes no claim
  about the caller's upstream allocation.
- Returned match and capture offsets are half-open UTF-8 byte ranges. Every
  boundary is therefore a valid scalar boundary.
- Matching is leftmost-first: choose the smallest start offset. For patterns
  with multiple matches at that start, ordered alternatives and quantifier
  preference determine a future reported extent according to a documented
  priority rule. The first boolean profile reports no extent, so its result is
  defined by existence as stated below.
  The rule must be pinned by examples and tests, including empty matches and
  nullable repetition before any later extent API is admitted; it must not be
  described merely as “regex compatible.”
- `is_match` reports existence. `find` returns at most one extent. Capture
  collection returns only numbered groups explicitly requested by the caller
  and is separately bounded by the capture limit.
- Boolean matching exposes two explicit modes: `FullMatch` requires the
  expression to cover the entire input, while `Search` accepts a match at any
  valid start position. The mode is a typed argument, not an implicit anchor
  rewrite performed by a host regex library.
- Search is unanchored unless the pattern contains anchors. Anchors are
  zero-width. Later profiles that add boundary assertions must define the
  Unicode predicate and version explicitly. No implicit locale-dependent
  behavior is permitted.
- Iteration emits non-overlapping matches in increasing start order. After an
  empty match, the iterator advances by one Unicode scalar (or terminates at
  end of input) so it always makes progress. Whether an empty match adjacent
  to a previous non-empty match is emitted must be specified consistently for
  `find_iter`, `captures_iter`, and replacement.
- Replacement accepts a restricted template with literal text and numbered
  capture references. It does not execute an arbitrary user callback in the
  bounded profile. Replacement is atomic from the caller's perspective: on a
  limit error it returns an error and no partial output as a successful value.

The Rust boolean profile's denotation is defined on scalar positions. Let
`s = (s0, …, s(n-1))` be the input scalars and let `⟦r⟧s(i)` be the set of
scalar positions reachable by matching expression `r` at position `i`:

- literal `c`: `{i+1}` iff `i < n` and `s[i] = c`; otherwise empty;
- class `C`: `{i+1}` iff `i < n` and `s[i] ∈ C`; dot uses
  `C = UnicodeScalars \\ {LF}`;
- anchor `^`: `{i}` iff `i = 0`; `$`: `{i}` iff `i = n`;
- empty concatenation: `{i}`; concatenation `r1 … rk`: relational
  composition of `⟦r1⟧s` through `⟦rk⟧s`;
- alternation `r1 | … | rk`: set union of branch endpoint sets;
- `r?`: `{i} ∪ ⟦r⟧s(i)`; `r*` is the least fixed point of
  `X = {i} ∪ ⋃(⟦r⟧s(j) for j in X)`; `r+` is one `r` step followed by `r*`;
- `{m}`, `{m,n}`, and `{m,}` are exactly `m`, between `m` and `n`, or at least
  `m` applications, respectively. Their semantics are independent of the
  bounded compiler's expansion strategy.

`FullMatch(r,s)` is true iff `n ∈ ⟦r⟧s(0)`. `Search(r,s)` is true iff there
exists `i ∈ [0,n]` with `⟦r⟧s(i) ≠ ∅`. The equation defines boolean existence,
not thread priority or a selected match extent. The independent evaluator uses
this relation directly; it does not use Pike VM instructions or execute the
production parser. Resource errors take precedence over returning either
boolean result.

## Independent resource limits

Each limit has a configured finite maximum and a typed error. Defaults belong
to an implementation profile and must be documented; applications may choose
smaller limits. Increasing a limit cannot disable a different limit. Counters
must use checked arithmetic, and a counter overflow is a limit error.

The complete API's budget object must expose separate fields equivalent to
`max_source_bytes`, `max_parse_steps`, `max_ast_nodes`, `max_nesting_depth`,
`max_compile_steps`, `max_repeat`, `max_program_bytes`, `max_input_bytes`,
`max_decode_steps`, `max_decoded_bytes`, `max_match_steps`,
`max_live_threads`, `max_vm_workspace_bytes`, `max_capture_slots`,
`max_iteration_steps`, `max_matches`, and `max_output_bytes`. An operation that does not use a category may ignore
that field; it may not borrow or silently reset another operation's budget.
SafeX sets no universal numeric defaults in this language proposal: an
implementation must publish finite defaults with its supported profile,
chosen from its audited caller needs and verified allocation/work accounting.
Until those values exist, the proposal is not an implementation conformance
claim.

| Budget | Counts and enforcement point | Required outcome on exhaustion |
|---|---|---|
| Source size | UTF-8 pattern-source bytes, checked before parsing | `PatternTooLarge` |
| Parse work | Parser transitions, AST nodes, and nesting depth; each is independently counted before visiting or allocation | `ParseStepLimit`, `AstNodeLimit`, or `NestingLimit` |
| Compiler work | AST visits, expanded copies, emitted instructions, and the checked-only emitted-program validation scan; charged in advance before emission | `CompileLimit` |
| Repetition width | Mandatory minimum and finite maximum numeric bounds, checked before expansion | `RepetitionLimit` |
| Compiled program memory | Actual or conservative bytes for instructions, class ranges/predicates, capture metadata, and owned tables; checked before growth | `ProgramMemoryLimit` |
| Input admission/decoding | Input bytes checked before decoding/materializing; decode steps charged before reading scalars. The borrowed `&str` boolean profile owns zero decoded bytes; any future materializing profile charges decoded bytes before allocation | `InputLimit` or `DecodeLimit` |
| Per-operation match work | VM instruction/closure visits, every class-range comparison and predicate evaluation across the entire boolean or extent operation; no fresh budget per candidate start | `MatchLimit` |
| Match state/workspace | Maximum live threads plus all VM list/decoder workspace bytes, charged before growth | `MatchStateLimit` or `WorkspaceLimit` |
| Aggregate iteration | Shared cumulative VM-work and match-count budgets across the whole iterator operation, not reset for each yielded match | `IterationLimit` |
| Replacement output | Maximum output bytes, checked before appending literals or expanded captures; replacement also consumes aggregate iteration and match-work budgets | `OutputLimit` |

An implementation may combine counters internally only if it preserves these
independently configurable and independently observable limits. The first Rust
boolean profile must enforce source size, parse steps, AST size, nesting depth,
compiler steps, repetition width, weighted program size/memory, input-byte
admission, decode steps, per-operation match work, live threads, and VM
workspace bytes. Pattern/input byte caps are checked before parsing or reading
input. The profile borrows `&str`, so decoded heap storage is zero and
`max_decoded_bytes` is unused (equivalent to zero); fixed decoder state is
included in `max_vm_workspace_bytes`. Any future operation that materializes
decoded input must enforce `max_decoded_bytes` before allocation. Match work
includes epsilon closure, failed candidate starts, range comparisons, and
predicate evaluations.

For the first checked Rust implementation, emitted-program validation is part
of `max_compile_steps`, not a separate budget. It scans the compiler's private
output before constructing a checked pattern and charges one unit per emitted
instruction, per explicit class-range entry in that output, and one fixed
header unit. See [SAFEX18](SAFEX18-rust-emitted-program-validation.md).

Capture-slot, aggregate-iteration, match-count, and output budgets become
mandatory before captures, iterators, or replacement are admitted to the
bounded profile. The memory account includes peak live match state, not only
the final program. Limits do not make work constant-time; they place a finite
ceiling on it.

## Results and failure behavior

The API distinguishes at least:

- `NoMatch` (a successful search result with no match);
- `InvalidPattern` (syntax or unsupported construct, with source span);
- `PatternTooLarge`, `ParseStepLimit`, `AstNodeLimit`, `NestingLimit`,
  `RepetitionLimit`, `CompileLimit`, `ProgramMemoryLimit`;
- `InputLimit`, `DecodeLimit`, `WorkspaceLimit`;
- `CompilerInvariant` (`SFX-INT-001`) for invalid checked compiler output;
- `MatchLimit` / `MatchStateLimit` / `IterationLimit` / `OutputLimit`;
- invalid input encoding or invalid replacement reference, where applicable.

The first boolean profile exposes `ParseStepLimit`, `AstNodeLimit`,
`NestingLimit`, `InputLimit`, `DecodeLimit`, and `WorkspaceLimit`; these remain
distinguishable from `InvalidPattern`, `CompileLimit`, and `NoMatch` at the Rust
consumer boundary.

Exhaustion is never converted to `NoMatch`, an empty result, a truncated
replacement, or a retry in an unsafe or unmetered engine. Callers must handle a
resource error as an error. A wrapper may map errors for presentation, but the
typed distinction must survive its internal control flow and logs/metrics where
available.

## Complexity and memory argument

For a compiled program, let `I` be its instruction count, `R` the total number
of stored class-range entries, and `Q` the sum of the documented worst-case
scalar-predicate evaluation costs. Define weighted program size
`P = I + R + Q` (with `I >= 1`). The Pike VM deduplicates threads by program
counter at each input position. Each position visits each instruction at most
once; matching a class also compares against at most its stored range entries
and evaluates its scalar predicates. Therefore a boolean operation performs at
most `P × (N + 1)` metered VM units when each instruction visit, range
comparison, and predicate unit costs one step, plus at most `N` scalar decode
steps. If an implementation uses a different unit scale, its published
weighted `P` and matching-step meter must state that scale. Unanchored search injects a
start thread at each position in the same VM pass; it does not rerun an
anchored matcher at every start. The bound is not `O(N)` independent of pattern
size. `max_match_steps` increments for each instruction/closure visit, each
class-range comparison, and each predicate evaluation according to its
documented weight. The VM workspace cap separately accounts for live thread
lists, seen-state arrays, and decoder state.

Compilation cost is separately bounded by parser/compiler work, repetition
width, and the program-memory cap, including class-range entries and predicate
metadata. Repetition must not expand before its minimum and finite maximum
pass `max_repeat`. The thread/capture representation has its own peak-state
cap. Captures can cost more than boolean matching, so the boolean bound must
not be reused as a complete memory claim for capture APIs.

Iteration and replacement repeat matching work and can produce output larger
than the input. Therefore they use cumulative operation budgets and an output
cap rather than inheriting a single-search claim. A replacement template may
duplicate captured input many times; the output cap applies even when matching
itself stays linear. All stated bounds refer to SafeX-metered work and owned
memory; host allocator bookkeeping and scheduling latency are outside the
abstract operation count and should be identified in implementation evidence.

## Language validation evidence

Validation covers the language definition as well as the matcher. The Rust
proof gate has three separate evidence layers:

1. **Grammar corpus:** one generated positive case for every production and
   construct ID, plus negative cases for every rejection ID, malformed token
   boundary, overflow, and diagnostic-span rule. An independent corpus
   generator starts from syntax-tree constructors and serializes patterns; the
   production parser must accept them into the expected normalized AST. A
   second generated corpus mutates one token/production at a time and checks
   the declared rejection category. In addition, enumerate every token sequence
   of length 0 through 3 over the exact finite token alphabet
   `T = {`a` `b` `0` `LF` `é` `U+0301` `.` `^` `$` `|` `?` `*` `+` `{` `}`
   `(` `)` `[` `]` `-` `\\` `(?:` `(?i)` `(?s)` `(?m)` `\\d` `\\D` `\\w`
   `\\W` `\\s` `\\S` `\\p{Nd}` `\\P{Mark}` `\\1` `\\k<x>` `(?=` `(?<=`
   `\\q` `,` `!`}` (40 tokens; 65,641 sequences). Concatenate tokens to form UTF-8
   source and compare the production parser's accept/reject class and
   normalized AST against an independent grammar recognizer. This is exhaustive
   only over `T^0 ∪ T^1 ∪ T^2 ∪ T^3`; it is not all source strings and does not
   cover every construct. The stable-ID positive/negative grammar corpus
   remains a separate required suite for every construct. Parser self-tests
   that reuse the parser as their only oracle are insufficient.
2. **Bounded exhaustive semantics:** compare the Pike VM's `FullMatch` and
   `Search` results against an independent denotational evaluator over the
   normalized AST for every generated pattern in the finite profile domain:
   AST depth at most 2, at most 4 AST nodes, repetition bounds from 0 through
   2, and character representatives `Σ = {a,b,0,LF,é,U+0301}` plus the
   explicit `^/$` anchor cases. Class constructors enumerate every subset of
   `Σ` and every ascending pair of scalar endpoints drawn from `Σ`, with
   positive and negated forms. This is complete for those finite class
   representatives and endpoint pairs; it does not enumerate every possible
   Unicode interval. Enumerate every input in
   `Σ^0 ∪ Σ^1 ∪ Σ^2 ∪ Σ^3 ∪ Σ^4` (1,555 strings), and every generated pattern
   against every input. Record the generated-pattern count and product case
   count from the domain generator. The independent evaluator operates on the
   normalized AST and must not call the Pike VM, production parser, or regex
   crate. This is exhaustive only over the declared finite AST/input domain;
   it does not cover all Unicode scalars, all source strings, all bounds, or all
   Rust executions.
3. **Beyond the finite domain:** deterministic property tests and seeded
   coverage-guided fuzzing compare the parser, denotational evaluator, and
   Pike VM on larger accepted/rejected cases. These are sampled evidence and
   must never be labelled exhaustive. Adversarial shapes include nested
   repetition, overlapping alternatives, long failing inputs, invalid UTF-8,
   source/AST/depth/compile/program/input/decode/match limits, and counter
   overflow. Time benchmarks support the work-counter argument; they do not
   replace it.

The Rust implementation's accepted grammar and execution semantics are
source-linked claims. `SFX-CLM-GRAMMAR-001` binds parser acceptance/rejection to
the canonical grammar and catalog; `SFX-CLM-SEMANTICS-001` binds boolean
FullMatch/Search results to the denotational evaluator over the stated finite
domain and sampled cases; `SFX-CLM-BOUNDS-001` binds typed errors to the
individual budget counters; and `SFX-CLM-CONSUMER-001` binds the selected
consumer's executed path to the checked API. Each generated evidence manifest
records the spec hash, profile/grammar version, construct IDs, Rust source
hashes, independent-model hash, corpus-generator hash, exact finite domain and
case totals, seed and iteration counts for sampled suites, toolchain identity,
and named assumptions. Every evidence identifier is derived from the exact
claim plus the content hashes of the spec, source, model, generator, and domain;
the report checker recomputes that binding from the current files rather than
trusting a stored hash string. This addresses the source/obligation hash
recomputation gap tracked by VER's WD-009. Any result whose spec,
implementation, model, generator, or profile identity does not match the
current tree is stale and cannot support the current claim. Certificates and
summaries are generated from executed evidence; counts, proof labels, or
certificate IDs must not be typed into a report by hand.

The assumptions record is itself structured: each assumption has a stable ID,
statement, owner, validation route, evidence reference, and status. An
unresolved assumption remains open and blocks any dependent claim. A manifest
cannot convert a missing check into a passing status by omission.

The independent AST evaluator is an executable reference model, not by itself
a formal proof. The normative denotational rules are the source for a
Warrant-derived model once text and the required set/sequence operations are
implemented and integrated. Formal Warrant or symbolic obligations may be
reported only when an actual integration lowers the real Rust exports and that
distinct model to a supported proof representation, with a checked certificate
and mutation controls. VER04l currently specifies text support but marks it
not implemented; Warrant v0/v1 have no text values. Existing VER tooling is
not presumed to model SafeX strings, scalar-set predicates, parser control
flow, or Pike VM state. Until each gap is closed, the obligation is
`unchecked`/`unknown`; no proof-backend widening is implied by this spec.
Tests observe execution, finite enumeration is finite, and a model proof is
conditional on the named model/runtime assumptions. None alone establishes a
proof for all inputs or a certification of safety.

Required sabotage controls make evidence falsifiable: mutate an accepted
grammar rule and require grammar/equivalence evidence to fail; mutate an error
classification and require diagnostics evidence to fail; remove a parser,
compile, input, or match charge and require the exact-boundary test to fail;
mutate Pike VM transition or thread deduplication behavior and require the
independent semantic comparison to fail; and inject a fallback branch and
require the consumer test to detect that it executed. Mutated runs are
negative controls and never emit passing evidence manifests.

Named assumptions for the first Rust profile include: Rust `&str` is valid
UTF-8; the Unicode scalar ranges and UTF-8 byte/scalar conversions follow the
Rust language contract; allocator and host process overhead are outside the
abstract memory count; the compiler and target execute the reviewed source as
specified; and all input reaching the selected consumer uses the checked API.
Each assumption needs an owner and validation route in implementation
evidence. Unresolved assumptions remain visible and block any claim that
depends on them.

## Migration and adoption

1. Inventory Rust regex callers and select one genuine consumer. Record its
   patterns, flags, operation, input-size source, captures, and replacement
   behavior. A caller's use of a safe Rust regex crate is a dependency question
   distinct from exposure to a backtracking engine.
2. Check the selected consumer's patterns against the SafeX grammar and pin
   current behavior with representative tests before changing execution.
   Unsupported patterns are rewritten when practical or moved to an explicit
   scanner with its own input and work bounds.
3. Implement and independently review the bounded Rust compile + boolean
   full-match/search profile. The selected consumer must use the typed API end
   to end and pass typed success, no-match, invalid-pattern, and
   resource-exhaustion outcomes through its public boundary without fallback.
4. Convert raw source to `CheckedPattern`, select operation-specific budgets,
   and handle errors distinctly. Never preserve an implicit native-engine
   fallback for rejected patterns.
5. Differential-test accepted full-match/search patterns against the former
   implementation for intended semantics. Independently test the enabled
   profile's limit boundaries and adversarial inputs.
6. Qualify captures, iteration, and replacement separately with their own
   budget enforcement and tests. Only after the Rust profile is reviewed and
   demonstrated should another language binding or migration begin.
7. Report a caller migrated only after the executing path is verified to use
   the checked implementation; merely storing a checked-looking value or
   adding tests does not establish coverage.

## Acceptance evidence for an implementation

- Grammar tests cover each accepted construct and each rejected non-regular or
  unsupported construct with stable, actionable diagnostics.
- For the first Rust profile, bound tests exercise the exact boundary and
  one-over-boundary case for source bytes, parse steps, AST nodes, nesting
  depth, compiler steps, program bytes, input bytes, decode steps, match steps,
  live threads, and VM workspace bytes, plus counter overflow. Repetition tests
  check both the mandatory minimum and finite maximum at `max_repeat` and one
  above it, including `{m,}`. Class-bearing match tests assert that each range
  comparison is charged. The tests use deterministic work counters and do not
  infer a resource bound from elapsed time. Decoded heap bytes are zero for the
  borrowed `&str` profile; a later materializing profile must add exact and
  one-over tests before it claims that budget.
- Deterministic adversarial tests cover nested repetition, overlapping
  alternatives, long failing inputs, and large finite repetitions for the
  first Rust boolean profile. Once later operations are admitted, add empty
  match, high capture-count, aggregate-iteration, and output-amplification
  boundary tests for those operations. Timing benchmarks support but do not
  replace accounting.
- Rust proof exit requires: published finite profile defaults; exact and
  one-over-limit tests for every enabled budget; semantic tests for full-match
  and search including anchors, alternation, LF dot behavior, Unicode scalar
  inputs, and byte-input admission;
  a real Rust consumer showing typed limit errors and no fallback; and an
  independent review of the checked parser, accounting paths, and consumer
  wiring. Passing these gates is evidence for this bounded profile, not a
  certification or proof that all risks are eliminated.
- A code review traces every allocation and work loop that can be driven by
  pattern or input data to its corresponding charge. If an operation cannot
  be charged, the implementation does not claim that operation is in the
  bounded profile.
- No unsupported syntax or resource error reaches an unsafe fallback. Tests
  include a negative control proving the fallback path is absent.
- Caller-specific differential evidence records any intentional semantic
  changes and confirms rewritten scanners' own bounds.

The first implementation may provide only a subset of the public operations.
Each operation becomes part of the SafeX profile only after its limits and
evidence are implemented. Until then, documentation must mark the gap rather
than imply that the Pike VM alone closes it.
