# VER04za — Warrant's lexer and parser are generated from its grammar

Parent: [VER04 §5, §11](VER04-warrant-language.md), [VER04c](VER04c-guarded-warrant-parser.md),
[VER04g](VER04g-typescript-warrant-compiler.md), [VER04j §10](VER04j-warrant-v1-extensions.md).

Status: draft. Owner direction (2026-12-26): "its TypeScript parser must parse all .warrant
files; the lexer and parser are generated from the tokens and grammar files, compiled ahead of
time into Rust and TypeScript, and bundled."

## 1. The problem

| | Accepts, of 893 `.warrant` files in the repository |
|---|---|
| Rust hand-written guarded parser (`warrant-grammar/src/parser.rs`, 4,194 lines) | 746 (143 of the 147 refusals are negative fixtures) |
| TypeScript `warrant-compiler` (hand-written, v0 only) | 113 |
| grammar-tools' generic parser over `warrant.grammar` | 53 (305 with comment lines before the header removed, of which 43 the Rust parser refuses) |

Measured on 2026-12-26 at `2698f60083`. VER04 contradicts itself here:

- **VER04 §5 forbids a hand-written parser.** It says "a handwritten parser inside a backend is
  forbidden" and "Do not bundle … a handwritten parser". It also requires that the grammar be
  expressed with the repository's `.tokens`/`.grammar` tools.
- **VER04 §11, VER04c and VER04g specify hand-written ones.** §11 splits off P006b, the guarded
  parser. VER04c and VER04g then specify hand-written recursive-descent parsers, because the
  shared generic parser could not meet the guard requirements.

What actually happened is that the grammar was frozen at P006a. VER04j, k, w and y extended
`parser.rs` instead of the grammar (VER04w: "a grammar change is a four-lane change"). The grammar
therefore does not describe:

- `record`, `variant`, tuples, projection and patterns;
- `vectors`, `Text`, `ensures`, `inout`;
- `Bits<N>`, `machine`, `refines`;
- the algorithm-profile refusals.

The generic parser could not replace the hand-written one, for these reasons. It is a runtime
packrat interpreter. Its depth cap counts rule calls, not tree depth (lesson #21525), and is
opt-in in Rust. It has no node or work budget. It builds untyped trees. Its errors echo token
text. And grammar-tools emits grammar *data*, never parser code.

## 2. Decision

1. `warrant.tokens` and `warrant.grammar` describe the whole language VER04 to VER04z define.
   They are the single source of syntax.
2. The lexer and parser in every language are **generated code**, emitted ahead of time by
   grammar-tools from those two files. The output is committed and bundled, and is not
   interpreted at run time. CI regenerates the output and fails on any byte difference.
3. Rules a context-free grammar cannot state live in one **validation pass**, written once per
   language against the typed AST. Its rule table is generated from a shared data file, so its
   diagnostics agree across languages. These rules are:
   - version and profile gating;
   - literal ranges;
   - `Bits` widths;
   - duplicate names;
   - table integrity;
   - field and constructor limits.
4. The hand-written parsers become **differential oracles** until §6 passes, and are then
   removed. VER04 §5 stands as written; §11's P006b, VER04c §2 and VER04g's parser sections are
   amended to point here.

## 3. The generated parser's contract

The generated parser must keep every guarantee VER04c gives, because it parses untrusted input:

- **Budgets.** `max_nodes`, `max_depth` and `max_parse_work`, with the VER04c defaults and
  ceilings. Depth is the depth of the **tree built**, so repetition folds track it as well
  (#21525). A tree of exactly `max_depth` levels is accepted; one more is refused.
- **No backtracking.** The generator checks that the grammar is LL(k) for a stated small k, and
  refuses to emit otherwise. No packrat table, no unbounded lookahead. Parse work is linear in
  the number of tokens.
- **Closed errors.** Every failure is `W0001` plus a closed kind, with an optional byte span.
  No token text appears in any message, field or `Debug` output (CWE-209).
- **Spans.** Every node carries a normalized range or a synthetic zero-width boundary, and maps
  to original bytes through the VER04a `SourceDocument`.
- **Layout.** The generated lexer emits INDENT, DEDENT and NEWLINE with VER04b's zero-width
  origins and its admission limits (1 MiB source, CRLF normalization, the W0001 refusals).
- **Typed AST.** Grammar rules carry AST-constructor annotations, a new grammar-tools DSL feature
  that ignores annotations it does not know, so that existing grammars are unaffected. The
  emitted parser builds the same typed `WarrantFile`/`Expression` structures the hand-written
  parser does today, so its roughly 120 dependent test files keep working.

## 4. Grammar completeness

A `warrant-syntax-v2` corpus (required by VER04j §10.1, never created) holds:

- one accepted case per construct;
- one refused case per refusal kind;
- every `.warrant` file in the repository, each labelled with the hand-written parser's verdict.

Each grammar addition lands with its corpus cases. The 43 files that the plain grammar accepts
but the Rust parser refuses must be refused by the validation pass.

## 5. Delivery

1. This spec, plus amendments to VER04 §11, VER04c and VER04g. Each amendment names this spec.
2. Grammar and tokens extended to all of v1, construct by construct, with the v2 corpus. The
   generic parser's verdicts are measured after each step, but no consumer depends on it.
3. The grammar-tools Rust backend: per-rule code generation, the LL(k) check, budget counters,
   annotations and closed errors. This is the riskiest step.
4. The TypeScript backend, generated from the same grammar. Its output is bundled into
   `warrant-compiler` and `test-bootstrap`, replacing their hand-written parsers.
5. The shared validation pass.
6. The differential gate (§6).
7. Callers switch over, the hand-written parsers are removed, and the lessons are recorded.

## 6. Acceptance

- **Same verdicts.** On every `.warrant` file in the repository and every v2 corpus case,
  generated Rust, generated TypeScript and (until removal) `parser.rs` agree. They give the same
  verdict, the same error kind and span on refusal, and the same AST on acceptance.
- **TypeScript parses everything that should parse.** The TypeScript parser accepts every file
  that is not a negative fixture (746 or more today).
- **Hostile shapes.** Adversarial depth, node and work cases are refused at exactly one past
  each limit, on a 2 MiB thread stack in a debug build.
- **Every check can fail.** Mutants of the grammar, the generator and the validation pass each
  fail a test: dropping one depth check, one rule or one refusal.
- **Byte-exact regeneration.** Regenerating every language's output reproduces the committed
  bytes.

## 7. Consumers

The owner also asked that a Warrant file define a package's interface, and that the contract
tests be generated from it: "all that engineers have to do is provide an implementation and we
will run the tests and point out all the things that failed". That generator is specified
separately. It needs this spec's typed AST in TypeScript as its input, so this spec comes first.
