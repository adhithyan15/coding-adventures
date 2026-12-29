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

Lexing MUST be linear in the source. Every profile's token grammar therefore
has an `UNTERMINATED` token taking all source after an unclosed quote. When no
earlier construct is refused first, the profile reports `Syntax` at that quote;
otherwise the earlier diagnostic stands. No grammar rule accepts the token.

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

### 2.2 P0b: first portable CPU semantic profile

P0b compiles unchanged P0a source containing only nonempty exact literals and
sequence to public, target-independent Pattern IR. Unicode literal data follow
the pinned emission semantics described below. Empty literals are a deliberate profile refusal;
grouping, sets, names, alternation, repetition and other source features remain
outside this first semantic slice. No full P0 or general Pomsky claim follows.

Expose explicit `Scope::{WholeText, AtStart, Search}` plus source limits, an IR
node limit and the existing VM limits. Scope is lowered into IR, never applied
by rejecting a completed first match afterwards. Keep Rust-flavor leftmost-first
and report-only ambiguity policies local to this frontend; SafeX source still
uses its own stricter checks. No cross-frontend snippet composition is exposed.
Retain literal source spans and the enclosing root span in IR. Translation is
an inert candidate; compilation always calls `CheckedPattern::compile`, including
its validators, lowering, workspace and ambiguity accounting. A syntax-tree
constructor or passing a snippet lint cannot authorize executable instructions.

The frontend's IR-node budget defaults to 4,096 and has hard ceiling 65,536;
count literals and a sequence root before materializing candidate nodes. VM
limits independently apply at the checked boundary and at runtime. Only Boolean
and selected-span queries are qualified here. An explicit read-only core accessor
has the generic VM contract, not additional Pomsky operation compatibility.
Frontend refusals retain static diagnostic IDs/profile/phase/source range;
core refusals retain their typed VM diagnostic and source span. No failure becomes
a negative match, and no compiler or matcher process runs inside the library.

#### Pinned per-literal emission semantics

P0a's decoded syntax values are not always the final matching values. In the
pinned compiler, `pomsky-lib/src/regex/mod.rs::Regex::codegen` (blob
`c40245534778a2fa6af9bab996d5ecd754effadf`) transforms CR while emitting each
literal: emit LF, consume the next scalar if present, drop it if LF and otherwise
emit that scalar unchanged. Thus a CRLF pair becomes LF, but consecutive CRs
become LF followed by CR. State resets for each literal: CR at the end of one
literal and LF at the start of the next match two LFs, not one.

P0b must preserve this observed/versioned behavior locally, with original source
spans. It must not normalize the whole source, change comment termination or
modify the shared VM/SafeX language. Bare CR does not end a `#` comment. The
transformation is linear in admitted decoded bytes and never grows them; source,
literal and IR budgets still apply. The original 148-case observations are
immutable: initial CR discrepancies are retained, with supplementary official
CR/comment/adjacent-literal/consecutive-CR and NUL cases. The independent model
must state this semantic distinction, rather than changing the observed output
to fit the first implementation. An owned control must detect omitted emission
and treating every CR as LF. This is fidelity to the pinned foreign compiler,
not a global language rule or a claimed correction to upstream semantics.

#### Reference and parity contract

Use official Pomsky v0.12.0 GNU release archive SHA256
`4081b2f172a62b001c23f924c01cb575fe1447096188168f745546abcef89c60`, verified
archive/ELF/executable identities and notices. Its inspected ELF dynamically
requires PCRE2-8, libgcc and libc; do not assume the release-note static-linkage
claim. The application-boundary reference invokes the absolute pinned executable
with `--flavor rust --json`, exact source on stdin, no shell and closed stdin.
Bound source, output, descriptors, process resources and elapsed time; kill/reap
on refusal. Resource limits are not filesystem/network sandboxing. Retain version,
source/output/executable/helper hashes, raw protocol and compilation failures.
No executable, dynamic loader grant or external compiler is shipped by this crate.

Compare retained official compiler output through the repository's already
approved Rust regex engine (the initial evidence uses regex 1.13.1, explicitly
not the upstream CLI test-runner's 1.12.2). Pin actual lock/compiler inputs for
each evidence run; this does not reproduce that upstream test-engine build.
Search uses the emitted regex, AtStart uses `\A(?:OUTPUT)`, and WholeText uses
`\A(?:OUTPUT)\z`. Compile scope before matching: a short first alternative is
not a reason to discard a later whole-input alternative. Compare Boolean and
half-open UTF-8 spans against both this reference and an independently written
finite literal/sequence model. Every offered scope, Unicode/escape/comment case,
budget refusal and source map has explicit evidence. Owned negative controls
must catch wrong scope/order, omitted admission and malformed IR at the core.
Fixtures are synthetic/source-derived finite evidence, not mined usage coverage.


### 2.3 P0c: positive ASCII character sets on the portable CPU

The next explicitly named profile, `pomsky-v0.12.0-p0c-ascii-set-cpu`, extends
P0b CPU translation to flat sequences of nonempty literals and positive ASCII
sets. P0a's public `parse` API and grammar remain syntax-only and unchanged.
CPU recognition uses a separate canonical grammar pair and generated native
projections, consumed through the shared lexer/parser rather than a handwritten
source parser. Examples are `['abc']`, `['a'-'z']`, and
`'id:' ['A'-'Z' '0'-'9' '_']`. A quoted set item contributes its decoded ASCII
characters; a range has exactly one ASCII scalar at each endpoint and requires
strictly ascending endpoints. Ranges include both endpoints. Duplicate and
overlapping members form a union. Empty items/sets, non-ASCII set members,
negation, named/Unicode classes, code-point syntax, intersection, grouping,
alternation and repetition remain profile refusals. Unicode literal atoms keep
the P0b contract. No full P0/Pomsky or cross-frontend composition claim follows.

The pinned `CharGroup::try_from_range` rejects equal as well as descending
endpoints. `UnicodeSet::try_into_char` explicitly excludes CR from singleton
literal optimization; singleton and multi-member sets therefore preserve CR.
The singleton class escape path emits `\r` directly without entering the
`Regex::Literal` newline-normalization loop. This differs from P0b quoted
literal emission. Official Rust-flavor observations must check singleton and
duplicate CR, CR/LF sets and literal/class adjacency against independently frozen
raw-membership expectations. Do not normalize class members or the entire source.

A set lowers to canonical sorted, disjoint, non-touching inclusive `Set` IR
ranges with its complete original bracket span. All atoms and any sequence root
are globally admitted against `max_ir_nodes` before candidate IR storage is
reserved. Earlier semantic atom/range buffers are separately bounded by source,
item, range, decoded-byte and work admission; `max_ir_nodes` alone does not
bound those buffers. The checked VM constructor remains mandatory and independently
rechecks the whole expression, including total class ranges and compile/runtime
limits; foreign profile policies do not weaken SafeX source checks.

Three additional caller limits are global to one CPU call: `max_class_items`
(default 4,096, hard ceiling 65,536), `max_class_ranges` (default 4,096, hard
ceiling 65,536), and `max_translation_work` (default 262,144, hard ceiling
4,194,304). Count written set items before decoding, normalized ranges before
storage, and conversion/lowering visits plus decoded-source bytes and bounded
ASCII membership work before performing them. Existing source/lexical/parser
limits still apply. One decoded-byte counter covers literal atoms and every
quoted class endpoint/member across the entire expression, including duplicates.
No per-class reset admits an aggregate over budget. Logical limits do not
promise recovery from process allocator exhaustion in shared dependencies.

Independent tests must compare all three scopes against an authored finite
membership model and separately constructed checked IR, including UTF-8 byte
spans, ASCII controls, duplicates, overlap, strict endpoint ordering and source
comments. Owned bad-choice controls must detect wrong union/endpoints/scope,
missing aggregate checks, and malformed stage/IR children; faults do not patch
providers, process state or allocators. Source/IR/work/range/storage refusals and
checked-core failures retain typed errors and never become negative matches.
Native reference processes remain bounded development application code, absent
from the reusable library. Existing dependency/capability grants are unchanged.

### 2.4 P0d: explicitly selected fixed-width choices

Add separate `parse_choices`, `translate_choices` and `compile_choices` entry
points, `ChoiceOptions`/`ChoiceLimits`, and profile
`pomsky-v0.12.0-p0d-fixed-width-choice-cpu`. Existing P0a `parse` and P0c
`translate`/`compile`, grammars, defaults and refusals remain unchanged. A new
inert syntax description preserves literal, set, sequence, choice and explicit
group spans. Its construction does not authorize execution. Choice compilation
always calls the checked VM constructor with the caller's unchanged VM limits
and the same local foreign-language policies as P0c.

Recognition uses a third canonical pair, `pomsky-choice.tokens` and
`pomsky-choice.grammar`, with generated native projections and the shared
bounded lexer/parser. The grammar is:

```ebnf
source = sequence ;
sequence = term { term } ;
term = literal | ascii_set | group ;
group = LPAREN sequence [ PIPE sequence { PIPE sequence } ] RPAREN ;
```

Literal and set productions retain P0c spelling/decoding. Plain grouped
sequences, recursive groups and explicitly grouped alternatives are supported;
bare alternatives, empty arms/literals, captures, names, repetition and other
operators are refused. A choice requires at least two arms, each recursively
eligible and of the same positive **UTF-8 byte width**. Scalar counts may differ:
`("é" | "ab")` has width two. Sequence widths use checked addition. Equal-width
eligibility is checked at every nested join, never merely at the outer root.
No Cartesian language expansion is performed. Group and root spans survive in
the inert AST and candidate IR, including their original parentheses.

The new profile conservatively refuses CR in decoded literal or class data,
including a range whose interior contains code point 13. CR in comments/trivia
does not trigger this semantic refusal. Legacy P0b literal emission and P0c
class CR behavior remain unchanged. The new restriction avoids assuming that
upstream optimization preserves per-literal CR behavior in choices; changing it
requires separate pinned observations and a profile amendment.

One options object and monotonically increasing work/data ledgers cover every
arm, nested group, sequence and class in a call. Existing source-byte, lexical
piece/descriptor/coordinate, decoded-byte, written-class-item, class-range,
translation-work and IR-node limits apply globally. No nested parser, arm or
group receives a fresh budget. Choice defaults and hard ceilings are:

| Limit | Default | Hard ceiling |
| --- | ---: | ---: |
| Parenthesized group depth | 8 | 16 |
| Arms in one choice | 16 | 16 |
| Aggregate choice arm edges | 256 | 4,096 |
| Semantic nodes | 4,096 | 65,536 |
| Semantic logical storage bytes | 1 MiB | 16 MiB |
| Candidate IR logical storage bytes | 1 MiB | 16 MiB |

Choice options default the shared parser's independent rule-depth limit to
128, attenuated to that hard ceiling. Before recursive recognition, inspect
bounded original tokens to guard parenthesis depth and per-choice/aggregate
arm counts, including malformed input. The shared parser still enforces its
own recursion bound. Source/piece/descriptor/depth admission bounds earlier
lexer/CST ownership; semantic node/storage and work checks precede typed buffer
allocation; IR node/edge/storage admission precedes candidate arena allocation.
IR storage prices node slots, sequence/choice child slots, literal bytes and
class-range slots. These are explicit logical allocation ledgers, not exact
allocator/RSS or OOM guarantees. An IR-only bound does not certify earlier
source, CST or semantic buffer storage.

Preserve all dynamic core compilation/runtime budgets and typed refusals. Scope
is compiled into IR before matching. Report-only ambiguity and leftmost-first
policies remain local to this foreign frontend; they do not weaken SafeX source
or snippet-composition checks. Only Boolean and selected full-span behavior is
qualified, not branch identity, captures, resource parity across engines or
general PEG/regular equivalence.

Tests first retain the immutable 21 common official projections from SAFEX31,
all 19,092 combined scope/text cells and their independent provenance. Their
ASCII pattern data do not cover new Unicode choice semantics: a separate small
Pomsky-only frozen official supplement must exercise equal byte/different
scalar widths, nesting and continuation. Compare direct IR against the frozen
references, an independently authored recursive model and separately built
checked IR. Keep malformed, variable-width, empty, CR-data, exact/under-limit,
aggregate sibling/join, Unicode source-span and core-refusal controls. Owned
fault parameters must detect missing budgets, malformed stage/IR children,
wrong scope/union or dropped arms without patching collaborators or allocators.
Finite synthetic evidence is not a usage rate, performance result or proof.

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
