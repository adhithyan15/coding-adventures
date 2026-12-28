# SAFEX27: A grammar-driven Pomsky frontend for SafeX VM

## 0. Status and upstream identity

Proposed; no Pomsky frontend is implemented by this document. The reference
release is Pomsky `v0.12.0`, commit
`7ae27085cf6e2e1ec016c7d5dd9cab10ee99cfe3`:
<https://github.com/pomsky-lang/pomsky/tree/7ae27085cf6e2e1ec016c7d5dd9cab10ee99cfe3>.
The tag was verified as a commit ref. Updating it requires a profile/version
amendment and new conformance evidence.

The frontend lowers supported Pomsky semantics directly to
[SAFEX21](SAFEX21-pattern-vm.md) IR. It does not ask users to rewrite source for
[SAFEX26](SAFEX26-execution-plans-and-simd-compilation.md) optimization. The
upstream compiler is a development oracle, not a shipping parser or matcher.

## 1. Use the repository's language tools

Add canonical `code/grammars/pomsky/pomsky.tokens` and `pomsky.grammar`.
Use `grammar-tools`, `GrammarLexer`, and `GrammarParser`, following the
[grammar authoring guide](../grammars/README.md) and `safex-lang` wrapper pattern.
There MUST be no handwritten alternative tokenizer/parser and no regex-string
transpilation as the primary compilation path. Typed AST conversion and semantic
lowering are separate from syntactic recognition.

The grammar pair is cross-validated, registered with the repository frontend
fixture ledger, and projected through the existing generator. Regeneration,
projection hashes, end-of-input checks, string escape decoding, lexical overlap
precedence, source spans, and accepted/rejected fixtures are release obligations.
Parsing a supported subset does not establish full Pomsky compatibility.

## 2. Versioned semantic profiles

P0 supports nonempty exact string literals, grouping, sequence, explicit finite
ASCII sets/ranges, ordered alternatives, and greedy repetition without captures.
The implementation first commits a complete syntax/semantics table derived from
the pinned upstream grammar and its Rust-regex output flavor. Names in that
table are upstream syntax; this document does not invent an English substitute.
API scope is explicit (`WholeText`, `AtStart`, or `Search`), and source anchors
retain their pinned meaning. Source is compiled unchanged within that profile.

P0 supports span/Boolean results only and refuses all capture constructs, rather
than dropping their output. Nullable expressions MAY parse, but operations whose
iteration conventions cannot be preserved are explicitly refused. Ordering is
preserved through the VM's leftmost-first policy, not SafeX-language ambiguity
rejection. Strictness of one frontend MUST NOT silently change another's meaning.

P1 may add captures, Unicode sets/case behavior, named definitions, and other
features only through separately specified, differentially tested amendments.
Each feature records exact Unicode version, option/flag behavior, capture
mapping and iteration behavior. Lazy repetition, lookaround, backreferences,
inline raw-regex escape hatches, unsupported flavor instructions, and imports
are initially refused. A valid but unsupported construct receives a semantic
refusal, not an approximate translation. Missing implementation is distinguished
from a deliberate policy restriction and from exhausted analysis budgets.

### 2.1 First delivery slice: P0a syntax only

Before P0 matching is activated, deliver a bounded syntax-only `safex-pomsky`
package using the canonical grammar pair and generated native tables. P0a
recognizes one or more quoted literals, separated by optional upstream whitespace
or `#` line comments. Single quotes preserve their contents, including backslashes;
double quotes decode only `\\` and `\"`. Empty strings may be represented by
the syntax tree; P0's nonempty/matching restrictions belong to later lowering.
No matcher, VM instruction emitter, external compiler or fallback is exposed.
Grouping, sets, repetition, names, options and alternatives remain outside this
first recognized syntax profile, without judging their upstream validity.

The pinned upstream evidence is `pomsky-syntax/src/lexer/tokenize.rs` (whitespace,
comments and quote termination), `parse/parser_impl.rs::parse_literal`, and
`parse/helper.rs::parse_quoted_text` at the reference commit. The grammar and a
companion inert fixture ledger record source URLs/hashes and independent expected
literal values/spans. The existing twelve-family language-frontends-v1 corpus is
specific to its Dart/Swift migration; do not silently widen that schema or its
consumer coverage. P0a uses a separate companion ledger and the same checksum,
full-input and independent expected-result principles. This refines §1's generic
fixture-registration requirement for this slice.

Use the shared lexer's bounded exact-range capture before parser recursion.
Bound source bytes, emitted pieces (including trivia and EOF), tokens, retained
range descriptors, coordinate work, decoded literal bytes and parser depth.
The source/token hard ceilings remain §3's; P0a's flat grammar needs no recursive
source nesting. Diagnostics have closed identifiers, phase/category and a UTF-8
byte range, with static bounded messages and pinned profile identity. Unsupported
profile syntax is not claimed invalid Pomsky. The public AST is a description,
not a checked or executable VM artifact.

Release requires canonical-pair validation, generated projection identity,
source-hash/fixture checks, quote/escape/comment/newline/Unicode and EOF cases,
limits at/under boundaries and owned fault-injection controls for decoding,
spans and dropped trailing input. A shared-lexer token hook is never used to
mutate another component's state. Owned provider-boundary faults must also test invalid ordinals/ranges, an
unexpected post-recognition token and refused literal storage. They are private
test choices, not public grammar mutation or a global allocator replacement.
Typed shared-lexer failures must map to bounded diagnostics without echoing
source. These controls test the consumer's handling of broken/refusing stages;
they do not prove the shared provider or allocator cannot fail.

Syntax-only evidence establishes neither
upstream differential matching nor full P0 support. Those remain separate
required evidence before direct IR compilation is exposed.

## 3. Proposed boundary and limits

A proposed `safex-pomsky` library exposes parse, translate, compile, and explain
operations with injected options. Translation returns a validated-candidate
`Pattern`, source mapping, profile identity, and output contract. Compilation
always invokes `CheckedPattern::compile`. No direct instruction construction
or optimizer bypass is public. No runtime upstream compiler process is started.

Before lexing/recursive parsing enforce source-byte, token, literal-byte,
class-range and nesting limits. Initial ceilings follow the SafeX wrapper's
1 MiB source, 65,536 tokens, and 32 source nesting levels; defaults are 64 KiB,
16,384 tokens, and 32 levels. These are independent of VM compile limits.
Rules/expansion/work and diagnostic bytes also have finite budgets. Unknown or
unsupported features do not acquire filesystem, environment, or process access.

Diagnostics include a stable identifier, source span, phase, upstream/profile
identity, supported alternatives where established, and one of `Syntax`,
`UnsupportedSemantics`, `NotImplemented`, `AnalysisLimit`, or `CoreRefusal`.
Refusal is never converted to a negative match. Optional external compatibility
fallback is a host decision and is not part of this library.

## 4. Evidence

Pin upstream source, build settings, license notices, fixture identities, target
flavor, and oracle executable digest before reference execution. For admitted
fixtures, compare the upstream compiler's Rust-flavor result through an
independent bounded reference matcher against the direct IR frontend. The
upstream compiler is not used to produce our shipping AST or IR.

Compare Boolean results, selected spans, ordering, and every offered operation.
Use upstream accepted/refused syntax fixtures, independently authored semantic
fixtures, and bounded generated cases. Add controls for incorrect alternation
order, escape handling, scope, end-of-input, and falsely accepted unsupported
features. Passing a common-IR demonstration is not a measurement of real Pomsky
usage or adoption. Original source samples and generated equivalents have
separate provenance under [SAFEX29](SAFEX29-paper-evidence-and-corpus-study.md).

Reference/accelerated VM modes must agree without changing source. Explain must
show the same plan as equivalent IR from other frontends, subject to identical
policies and limits. Newly introduced dev dependencies or external tools need
the repository's exact approval and capability treatment; the earlier
`safex-lang` dev-only approval grants nothing to this new component.

## 5. Acceptance

A release includes grammar/fixture ledger updates, generated projection checks,
profile support matrix, bounded parser tests, independent semantic comparisons,
BUILD/fmt/Clippy/policy/security qualification, package README and changelog.
No live compatibility or performance claim precedes that evidence. Delivery
milestones and dependencies are defined in
[SAFEX30](SAFEX30-simd-frontends-implementation-plan.md).
