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

- Alternatives consume input and their first-character sets are disjoint.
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
