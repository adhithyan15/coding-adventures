# SAFEX28: A semantics-preserving Rosie subset frontend

## 0. Status and reference

Proposed; this is not an implementation or full-Rosie compatibility claim.
Reference Rosie `v1.4.1`, commit
`24dd25e12e650595bb9d37e2d4d12eb45408487a`, verified from the upstream tag API:
<https://gitlab.com/rosie-pattern-language/rosie/-/tree/24dd25e12e650595bb9d37e2d4d12eb45408487a>.
The project describes its PEG foundation at <https://rosie-lang.org/about/>.

Rosie ordered choice and repetition MUST NOT be relabeled as ordinary regex
alternation/repetition. A semantics-preserving adapter to
[SAFEX21](SAFEX21-pattern-vm.md) is possible only for an admitted subset or a
future specifically implemented PEG execution contract.

## 1. Shared tools, independent semantics

Add `code/grammars/rosie/rosie.tokens` and `rosie.grammar`; use `grammar-tools`,
`GrammarLexer`, and `GrammarParser` through a bounded wrapper. The
[grammar authoring guide](../grammars/README.md), generated projection checks,
frontend fixture registration, full-input parsing, and typed AST conversion
apply. There is no handwritten parallel parser and no substitution of regex
parsing for RPL syntax. Whitespace, implicit token rules, escapes, entry mode,
and match/output semantics must be taken from the pinned upstream version.

Lexing MUST be linear in the source. Both token grammars therefore take all
source after an unclosed quote as `UNTERMINATED`, and the rest of the line after
an unclosed bracket as `UNTERMINATED_CLASS`. When no earlier construct is
refused first, the unclosed quote is reported as `Syntax` and the unclosed
bracket as outside the profile (upstream classes can nest and span lines);
otherwise the earlier diagnostic stands. No grammar rule accepts either token.

Before activation, commit the normative subset grammar, option table, and
reference invocation contract. Recognizing a token spelling is not semantic
support. No source construct may be silently discarded.

## 2. R0 profile

Initial R0 supports closed expressions containing nonempty exact ASCII literals,
explicit ASCII sets, grouping and sequence, with span/Boolean output only.
It refuses captures, recursive rules, imports, predicates/lookaround, embedded
actions, boundary-sensitive token rules without established equivalence, and
other unsupported semantics. Output encoders and extraction functions are not
silently treated as matchers. Source outside R0 is refused with a spanned reason.

R0 may admit ordered choices and repetitions only after a committed eligibility
checker establishes all of the following for their actual call sites:

- Alternatives consume input and their first-character sets are disjoint,
  unless the separate recursively equal-width R0d contract in section 2.4
  establishes equivalence instead. That contract may admit overlapping arms.
- Repeated bodies consume input, have an established unique decomposition,
  and cannot consume a first character needed by a following expression.
- Follow facts include enclosing continuations and the entry scope; checking
  only adjacent syntax is insufficient.
- No capture, predicate, history, or implicit-token effect invalidates the facts.

The checker is conservative and bounded. A failure to establish these sufficient
conditions returns `UnsupportedSemantics` or `AnalysisLimit`; it does not claim
the source is invalid Rosie. Uncertain or nullable choices/repetitions are
initially refused. Supporting general PEG commitment requires a separate VM
extension; ordinary Pike ordering alone is insufficient.

The conformance suite MUST contain these abstract semantic distinctions (they
are AST descriptions, not assertions about RPL surface punctuation):

1. `Sequence(OrderedChoice("ab", "a"), "b")` on `"ab"`: a committed first
   alternative can make the sequence fail, whereas regex backtracking could
   revisit the shorter alternative.
2. `Sequence(PossessiveRepeat("a"), "a")` on `"a"`: PEG repetition need not
   surrender input to the continuation as a regex repetition might.

Neither may pass through an unsound generic lowering. Additional nested and
nullable controls must detect incorrect FIRST/FOLLOW eligibility checks.

### 2.1 First delivery slice: R0a syntax only

Before matching is activated, `safex-rosie` recognizes only a solitary
double-quoted literal or an explicit raw brace group containing one or more
literals/raw groups. Raw-group structure and every literal/group UTF-8 byte
range remain in the inert public syntax tree. An unbraced multi-element
sequence, parentheses, names, sets, comments, PEG choices/repetition, imports,
predicates, bindings and denote strings are outside this slice. It emits no
Pattern IR, VM instructions, matcher or upstream subprocess.

Literal data is initially nonempty printable ASCII (`0x20..=0x7e`), with only
escaped double quote and backslash decoded. Other upstream escapes, empty
literals, controls and non-ASCII data receive a profile refusal, not a claim
that upstream Rosie rejects them. Source trivia is only ASCII space, tab, CR
and LF. Full-input recognition uses the canonical shared grammar and generated
native projections. Typed AST conversion follows recognition; it is not an
alternative syntax parser.

The pinned `rpl/rosie/rpl_1_3.rpl`, `src/lua/ast.lua`, `expand.lua`,
`compile.lua` and `ustring.lua` establish quote syntax and decoding, raw groups,
and the important distinction that **ambient/top-level sequences and parenthetic
groups are cooked**: boundaries are inserted between their elements. Explicit
raw braces suppress insertion, but nested parentheses restore cooked behavior.
R0a refuses those parentheses rather than approximating their semantics.
The upstream `doc/rpl.md` is titled RPL 1.2; the pinned grammar file says RPL
1.3. These are source-derived observations, not executable conformance results.

Admission precedes lexer ownership: source bytes have a 1 MiB hard ceiling and
64 KiB default. Bound all emitted pieces including trivia/EOF (65,536 hard,
16,384 default), retained lexical descriptors, coordinate work, decoded bytes,
AST nodes/conversion work and shared-parser depth. A flat pass over the shared
token stream caps raw-brace nesting before parser recursion (32 hard/default);
quoted braces never count as nesting. There is no source-recursive pre-parser.
The shared parser also opts into a finite rule-depth cap (128 hard/default).
Allocator exhaustion inside shared providers is not claimed recoverable.

An independent companion fixture ledger pins upstream source URLs/hashes and
canonical grammar hashes with hand-authored expected structure, values, byte
ranges and refusals. It is separate from the twelve-family frontend migration
corpus. Release checks require projection identity, full input, ASCII/data and
Unicode refusals, quote/escape/trivia rules, exact/under limits, nesting, raw
versus cooked groups and EOF. Private owned fault choices exercise incorrect
decoding, shifted spans, flattened raw groups, dropped suffixes, disabled
nesting admission, inconsistent provider ordinals/ranges/kinds and refused
storage. Typed provider errors map to bounded static diagnostics. No global
provider/allocator mutation or default host capability is introduced.

R0a syntax evidence grants neither general Rosie compatibility nor permission
to lower PEG constructs to regex semantics. Official executable reference
conformance and operation/result contracts remain required before matching.

### 2.2 R0b: bounded literal/raw-group CPU translation

The next development slice translates exactly the R0a syntax profile, with no
grammar or data widening. A literal becomes an exact-case public IR literal;
each raw group becomes an ordered sequence node, including one-child groups.
The original quote/brace byte spans remain on their corresponding nodes. No
cooked sequence, token boundary, choice, repetition or foreign frontend source
is admitted through this path. A public candidate IR description is not an
executable certificate: compilation always calls `CheckedPattern::compile`.

`Scope` is explicit: `AtStart` (the default, matching the upstream prefix entry),
`WholeText` (complete input), or `Search` (first occurrence). These constrain
execution before matching, not by filtering an unconstrained returned match.
Only Boolean and selected half-open UTF-8 byte spans are offered as R0b
operations. Input text may contain Unicode or NUL even though pattern literal
data is printable ASCII. There is no normalization, case folding, extraction,
iteration qualification, external runner or implicit compatibility fallback.

Caller options independently supply source limits, VM limits, scope, maximum
IR nodes (4,096 default; 65,536 hard) and lowering work (16,384 default;
262,144 hard). A bounded sizing walk charges each AST node and child edge,
checks the node cap, then admits the entire emission walk before allocating
IR storage. A nonempty N-node tree costs `4N - 2` such work units across both
walks. Literal values move into IR without an extra byte-copy/normalization
pass. Parent child-id vectors are bounded by the already sized tree. Checked
core compilation separately enforces all of its own limits and operation
permissions. Frontend/core refusals remain typed errors with source locations;
none is converted into no-match. Generic checked-core access grants no extra
Rosie semantic qualification.

Development evidence compares admitted source against independently authored
literal values and a finite string model in all three scopes, plus separately
constructed checked VM IR. Include source trivia and nested group spans,
UTF-8/NUL input, exact and one-under node/work/core limits, and private owned
controls for scope/order/spans, omitted limits, malformed child ids and storage
refusal. Production calls expose no control switch or host authority. The
canonical grammar and R0a companion ledger stay unchanged; CPU cases use a
separate schema/provenance. Cross-frontend snippets are not registered here.

R0b remains an experimental development profile until its separately pinned
official reference cases are recorded. Synthetic model/VM agreement is not
official Rosie executable conformance, broad compatibility or a performance
claim. Section 4's reference evidence remains a release obligation for any
claimed qualified matching semantics.

### 2.3 R0c: explicit ASCII lists and ranges on the CPU

R0c adds a nonliteral feature to the raw profile: one uncomplemented character
list `[abc]` or one range `[a-z]`, either solitary or as an item inside raw
braces. List members and range endpoints are unescaped ASCII alphanumeric
characters or underscore. A list is nonempty and contains no duplicate members;
a range has exactly two endpoints, with the first strictly before the second.
Range membership includes every intermediate ASCII codepoint, including the
punctuation inside `[A-z]`. This is not a list of regex-style range fragments:
`[a-zA-Z]`, nested unions, named/complemented classes, class escapes, literal
punctuation/whitespace in class spellings, Unicode endpoints, and empty classes
are outside the admitted profile. Literal data and raw/cooked rules stay as in
R0b. The canonical shared grammar recognizes complete class tokens and syntax;
separate typed conversion validates class data. There is no alternative parser.

The pinned `ast.lua` rejects duplicate character-list members; `compile.lua`
rejects reversed and equal range endpoints. These cases receive a spanned
frontend refusal, never a successful no-match. The broader upstream class
language is not declared invalid merely because R0c refuses it. Public syntax
and matching profile identifiers advance to R0c; historical R0a/R0b ledgers and
reference data remain immutable evidence for their original finite observations.
A new companion ledger pins the changed grammar projections and class facts.

The inert AST distinguishes an ordered list from an endpoint pair and keeps its
whole bracket source range. Translation produces the VM's canonical `Set` IR
(the character-class node), not a regex string, enumeration of literal choices,
or foreign executable. Lists are sorted and adjacent members coalesced into
canonical disjoint ranges. Range endpoints remain one inclusive range; no
per-codepoint expansion is needed. Every group and literal keeps its original
node/span. Compilation always uses `CheckedPattern::compile`.

`SourceLimits.max_class_items` bounds the aggregate list members plus range
endpoints across all nested groups (4,096 default, 65,536 hard). Conversion
charges each inspected class source byte and checks the class-item bound before
reserving AST member storage. AST nodes, source bytes, pieces, parser/nesting,
literal bytes and conversion work keep their independent limits. Class count
does not reset at group boundaries. Lowering charges one unit per class item in
each walk, in addition to `4N-2` node/edge units, and admits the whole emission
cost before allocating any IR node, child vector or class-range storage. It
uses the existing node/work options and hard ceilings. There is no unbounded
class expansion or implicit execution authority in the public syntax.

Default AtStart and explicit WholeText/Search contracts remain unchanged. Every
admitted class consumes exactly one ASCII byte/scalar; exact literals have fixed
nonzero length. Finite independent atom-membership models, separately assembled
checked VM IR and separately retained official native-prefix observations are
distinct evidence. The existing host Search/WholeText projections are justified
only for this fixed-length, single-path sequence profile. They do not establish
general PEG choice/repetition, captures, extraction or Unicode-class semantics.

Tests must cover every ASCII input value, non-ASCII/NUL text, the punctuation
inside `[A-z]`, list ordering/coalescing, raw nesting/trivia and original spans,
all refused syntax, global class budgets, exact/one-under conversion and lowering
work, and core resource refusals. Owned private faults must falsify class
membership/endpoints, canonical ordering, omitted class budgets, work admission
and class storage refusal. Providers and other frontends are never patched.
No foreign/snippet compiler path, new third-party dependency or host runner is
introduced. SIMD, performance and general Rosie compatibility remain unclaimed.

### 2.4 R0d: explicitly selected, fixed-width raw choices

R0d is a new opt-in profile. Existing R0c `parse`, `translate`, `compile`,
options/defaults and choice refusals remain intact. New `parse_choices` takes
source, `SourceLimits` and `ChoiceLimits`; `ChoiceOptions` combines existing CPU
`Options` with those choice limits for `translate_choices`/`compile_choices`.
Distinct syntax/match profile identifiers appear in outputs and diagnostics.
A narrow choice-error wrapper preserves the typed underlying frontend/core
refusal, source span and code while identifying the requested profile. The
same `CompiledPattern` offers Boolean/span operations; compilation still calls
`CheckedPattern::compile` and has no implicit compatibility fallback.

Pinned upstream `doc/rpl.md` lines 510–531 states that adjacency and `/` have
equal precedence and associate right. Therefore `a b / c d` must not be read as
the regex-like choice `(a b) | (c d)`. New canonical `rosie-choice.tokens` and
`rosie-choice.grammar` use the shared language tools and factored grammar:

```ebnf
source = item ;
item = literal | ascii_class | raw_group ;
raw_group = LBRACE item raw_tail RBRACE ;
raw_tail = SLASH item { SLASH item } | { item } ;
```

Each choice arm is one item; a multi-item arm needs its own raw braces.
`{"ab" / "cd"}`, `{{"a" [bc]} / {[de] "f"}}` and
`{"x" {"a" / [bc]} "y"}` are eligible syntax candidates. The ungrouped mixed
form `{"a" "b" / "c" "d"}` is conservatively refused rather than reinterpreted.
No bare choice, cooked group, nullable/empty arm, repetition, predicate, name,
capture, import, comment or new literal/class data is admitted. A slash inside
a literal/class stays token data and never becomes a branch delimiter. The
original R0c canonical grammar/tokens and generated projections stay unchanged;
shared bounded stage/conversion helpers take an owned profile/table selection.
No hand-written alternative source recognizer is introduced.

The new inert AST records a choice's original ordered arms and whole brace byte
range. Width analysis is recursive: a literal has its nonzero ASCII byte
length, a class has width one, sequence adds widths with checked arithmetic,
and choice requires all child widths to be identical and positive. No capture,
predicate, boundary insertion or mutable semantic action is allowed. At a fixed
start, every successful child therefore ends at the same byte offset; a
continuation cannot distinguish PEG commitment from retrying another successful
arm. This is a capture-free Boolean/selected-full-span equivalence argument,
not equivalence of captures, resource accounting or general PEG behavior.
`{{"a" / "ab"} "c"}` on `abc` demonstrates the boundary: PEG fails after
committing to `a`, while ordinary regex retry can succeed. R0d refuses the
unequal-width choice before executable construction.

Each raw choice lowers to one ordered public `NodeKind::Choice`, with the
existing leftmost-first VM policy and original source span. Sequence/raw-group
spans remain preserved. Do not distribute branches, enumerate a Cartesian
language, normalize source or silently deduplicate arms. Duplicate/overlapping
equal-width arms may be admitted; their order is checked structurally because
Boolean/span observations alone cannot reveal which successful arm ran.
AtStart remains the default; WholeText/Search retain explicit existing scope
contracts. The checked VM still independently enforces its own program,
ambiguity, operation, input, workspace, decode, work, live and result limits.
Frontend/VM refusals never become successful no-match observations.

`ChoiceLimits` has independently attenuated defaults/hard ceilings of 16 arms
per choice, 256 aggregate arm edges and 64 choice nodes across the source.
The existing raw nesting cap of 32 includes choice braces. Before shared parser
recursion, a flat typed-token budget guard counts braces and direct slash tokens:
the first slash within a group charges two arm edges and one choice node;
later slashes charge one edge each. It cannot recognize or accept source; the
shared grammar remains authoritative. Quoted/class data never counts. Global
arm/node counts do not reset at nested groups. All existing source, lexical,
descriptor, parser, AST, decoded-byte, class-item and work limits remain active.

Conversion charges each recognized node/token/arm before new owned vector
reservations; it independently enforces global branch budgets and uses fallible
storage with owned refusal controls. A bounded sizing walk separately charges
nodes, edges, literal/class data and width checks, proves common widths and
admits the complete lowering work before final IR arena/link/range allocation.
The IR node limit governs that final arena; earlier syntax buffers are bounded
by their own stage budgets. For N nonempty AST nodes, L decoded literal bytes
and C class items, these three walks cost `6N-3+L+3C` logical work units. The
legacy two-walk cost remains unchanged. Integer overflow is a typed analysis refusal.
There is no resource-meter or safety-policy bypass, new VM executor, host
process/FFI service or dependency exception.

Before implementation, independently frozen model/source/text recipes at
`71bfa4ed551c7a99e9358f7fcd0edeb648a3a5f3` established 21 finite authored
trees per frontend. A separately reviewed bounded reference collector observed
all 21 unchanged Rosie sources and 9,546 scope/text cells, including 7,341
native prefix queries, with no refusals/discrepancies. Initial Rosie input SHA256
is `d6ad3b739bfd7fa7871638604bd43902cb135e2bb28539ab8166acdc6f88fad4`;
the complete observation SHA256 is
`197bbbb854a843dd6e20c5bf806b6e83aa967b30d29930a77fcf605944b316b1`.
These finite capture-free observations and independent raw-protocol/projection
audits are separate from later SafeX implementation parity. Retain their full
initial/observed bytes, raw frames, tool identities and scoped host adapters.
Do not repair inputs after observing output or claim representative coverage.

Qualification preserves all prior fixtures/refusals and adds independent
model/checked-IR/native-output comparisons in every scope, original arm/group
spans, grouped precedence, overlap/duplicates/nesting, Unicode/NUL input and
every ASCII input byte. Test global/per-choice/choice-node/depth and work/node
limits at exact/one-under boundaries, malformed CST/provider output, EOF and
storage refusals. Owned faults must expose unequal-width admission, dropped
arms/continuations, wrong order via AST/IR inspection, wrong scope/span/child,
omitted aggregate charges and refused arm/IR storage. Runtime and old evidence
remain frozen during coverage; new native/profile/export files use private
paths. No full-language, capture-tree, readability, performance or SIMD claim
follows from this slice.

## 3. Boundary, policies, and refusal

A proposed `safex-rosie` exposes parse, translate, compile, and explain. It emits
public `Pattern` IR and always uses `CheckedPattern::compile`; it never injects
native code or raw bytecode. Entry mode is explicit and paired with the exact
upstream API invocation used for comparison; prefix matching is not silently
changed to whole-input or unanchored matching. Native outputs are compared only
under the offered span/Boolean contract.

Use independently bounded source, tokens, syntax depth, semantic work, FIRST/
FOLLOW facts, expansion, diagnostic bytes, and VM compile budgets. Initial
source ceilings/defaults follow SAFEX27. Imports are disabled in R0; a future
resolver must be injected, bounded, and cycle checked, without ambient file
access. The library starts no upstream matcher subprocess and has no implicit
external-engine fallback.

Explain names the profile, scope and relevant commitment semantics, eligibility
facts/refusals, and the underlying VM plan. Diagnostics distinguish syntax,
unsupported semantics, missing implementation, analysis exhaustion, and core
refusal. Unsupported complexity is not automatically a reason to recommend a
specific parser; guidance must follow the concrete requirement observed.

## 4. Conformance and accelerated execution

Pin upstream source/build/license and reference executable identity. An
application-boundary test runner may invoke the official Rosie reference through
scoped interfaces; production libraries do not acquire its authority. Use actual
upstream acceptance and match behavior plus an independently written finite PEG
model. Compare admitted expressions over bounded alphabets and texts, including
whole/prefix modes and input suffixes that distinguish commitment behavior.

Grammar tests, FIRST/FOLLOW controls, memory/work boundaries, EOF, Unicode
refusals, and malformed source are required. Every admitted lowered expression
must agree under VM reference and [SAFEX26](SAFEX26-execution-plans-and-simd-compilation.md)
accelerated modes. An optimization must not require rewriting RPL source.

Synthetic equivalence cases demonstrate interoperability only. Real upstream
examples, synthetic samples, and mined source have separate provenance and
coverage denominators. No general compatibility percentage or parsing-language
coverage is inferred from R0 tests.

## 5. Release

R0 requires its grammar/profile contracts, independent conformance, package
BUILD/fmt/Clippy/policy/security checks, capability/dependency review, README,
and changelog. Broader profiles are separate spec-first changes. See
[SAFEX30](SAFEX30-simd-frontends-implementation-plan.md) for sequence and
[SAFEX29](SAFEX29-paper-evidence-and-corpus-study.md) for publication evidence.
