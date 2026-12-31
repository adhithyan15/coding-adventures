# VER04za — Warrant's lexer and parser are generated from its grammar

Parent: [VER04 §5, §11](VER04-warrant-language.md), [VER04c](VER04c-guarded-warrant-parser.md),
[VER04g](VER04g-typescript-warrant-compiler.md), [VER04j §10](VER04j-warrant-v1-extensions.md).

Status: draft for the grammar-generated Warrant front end. The owner's
direction is to generate and bundle the lexer and parser ahead of time in
Rust and TypeScript from the same tokens and grammar. The TypeScript front
end covers every Warrant document admitted by its lane, including the
contract surface in [VER37 §3](VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md#3-the-warrant-surface-for-defining-interfaces).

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

The grammar gained v1 header and literal tokens and the profile header after
P006a. Later bodies and admission rules primarily landed in `parser.rs`.
The remaining grammar work includes these surfaces:

- `record`, `variant`, tuples, projection and patterns;
- `vectors`, `Text`, operation-level `ensures`, `inout`;
- `Bits<N>`, `machine`, `refines`;
- the algorithm-profile refusals.

The generic parser could not replace the hand-written one, for these reasons. It is a runtime
packrat interpreter. Its depth cap counts rule calls, not tree depth (lesson #21525), and is
opt-in in Rust. It has no node or work budget. It builds untyped trees. Its errors echo token
text. The current TypeScript [grammar-tools compiler](../packages/typescript/grammar-tools/src/compiler.ts)
emits typed `TOKEN_GRAMMAR` and `PARSER_GRAMMAR` objects. Those objects are
input data for a generic lexer or parser. The Warrant front end needs a
code-generation backend that emits the scanner and parser operations.

## 2. Decision

1. `warrant.tokens` and `warrant.grammar` are the single source of syntax for
   the supported document versions and profiles. Add later syntax in its own
   language slices, including [VER04aa external names](VER04aa-warrant-external-names.md)
   with version admission and roster conformance under that spec.
2. The lexer and parser in every language are **generated code**, emitted ahead of time by
   grammar-tools from those two files. The output is committed and bundled, and is not
   interpreted at run time. CI regenerates the output and fails on any byte difference.
3. The parser checks the version and profile in the header before entering a
   body rule. It limits digit length before conversion, checks literal and
   `Bits` ranges when parsing them, and enforces field and constructor limits
   while building those nodes. Keep declaration-local checks, including
   duplicate fields and table integrity, at the reference parser's declaration
   checkpoints. Rules that need the full AST run in a final **validation pass**.
   Generate shared rule data and preserve the observable diagnostic precedence
   of each supported entry point.
4. The hand-written parsers become **differential oracles** until §6 passes, and are then
   removed. No consumer switches to a generated parser before then. VER04 §5 stands as written;
   VER04 §11's P006b, VER04c's "Parser architecture and consumption contract" and VER04g's parser
   sections are amended to point here. VER04c's budgets, ceilings and closed error model stay
   normative after the hand-written parser is gone: they are this spec's §3.

## 3. The generated parser's contract

The generated parser must keep every guarantee VER04c gives, because it parses untrusted input:

- **Entry points.** Every public parse entry runs lexing, parsing and the validation pass
  (§2 item 3), in that order. An unvalidated AST is never exported, and a refusal returns no
  partial result.
  - The lanes of VER04w §9, as extended by VER04y, stay normative. The default entry
    (`parse_document`) refuses a `profile hardware` or `profile machine` document with W0809.
  - Only a separately named entry (`parse_hardware_document`, Rust only) accepts one. There is
    never an options flag.
  - The TypeScript entries refuse all profile headers with the existing
    `UnsupportedProfile` diagnostic. For input that passed source and layout
    admission, a valid unsupported header takes precedence over a body
    syntax error. A separate diagnostic change follows [VER04w §9.3](VER04w-warrant-bits.md#93-who-reads-warrant-source-and-what-each-does).
- **Budgets.** `max_nodes`, `max_depth` and `max_parse_work`, with VER04c's ceilings and the
  defaults `parser.rs` applies (see Work below). Depth is bounded twice, as in VER04c:
  - **Call depth.** Every recursive call spends depth before it recurses, so parentheses and
    precedence ladders, which use stack without adding tree depth, are bounded too.
  - **Tree depth.** The depth of the **tree built** is bounded, so repetition folds track it as
    well (#21525). A tree of exactly `max_depth` levels is accepted; one more is refused.
- **Work.** Work is charged exactly where `parser.rs` charges it: one unit per token consumed
  (`advance`), and one per step of a bounded lookahead scan (today `is_widths_ahead`). A single
  `peek` and a rule entry are free; depth and the LL(k) bound already limit them. Rust and
  TypeScript count the same way, so boundary verdicts agree.
  - The default is the fixed `DEFAULT_MAX_WORK` = 196,608 that `parser.rs` applies today, and
    the ceiling stays 3,145,728. This replaces VER04c's "3 * token_count" default, which the
    code never used.
  - If the generated code needs more steps per token than the hand-written parser, that is a
    generator defect, not a reason to raise the budget.
  - Constructs that look ahead without a fixed bound today (`is_widths_ahead`) are reworked to
    a bounded k without changing any verdict.
- **No backtracking.** The generator checks that the grammar is LL(k) for a stated small k, and
  refuses to emit otherwise. It also refuses reachable rule cycles that can
  return to the same rule without consuming a token and repetitions whose
  body can succeed without consuming a token. Together with bounded lookahead,
  those checks keep parse work linear in the number of tokens.
  The TypeScript grammar tools expose an explicit token-progress check for
  the executable generator. Starting from the first rule, it examines every
  reachable rule, including calls after a required token. For each such rule
  it checks whether following calls through nullable prefixes can return to
  the same rule. Lookahead and adjacency can succeed without consuming a
  token and therefore do not establish progress. A repeated body must
  consume a token on success. A separated repetition may have a nullable
  element when its separator always consumes a token on later iterations.
  The generator also needs its separate bounded-lookahead check.
- **Closed errors.** Each lane uses its stable diagnostic code or kind and
  source location. Preserve the code, kind and span wherever the entry point
  exposes them.
  - Rust uses W0001 or the specific code VER04j, VER33, VER04w or VER04y fixes. Today those
    are W0101, W0201, W0708, W0801..W0805, W0808..W0811 and W0814..W0816, with VER04w §9.2's
    fixed W0809 text.
  - No token text appears in any message, field or `Debug` output (CWE-209).
- **Spans.** Every node carries a normalized range or a synthetic zero-width boundary, and maps
  to original bytes through the VER04a `SourceDocument`.
- **Admission and layout.**
  - The generated lexer takes **bytes**, not a decoded string, in both languages, and applies
    VER04a in full. UTF-8 decoding is fatal (no replacement characters). A BOM, NUL or bare CR is
    refused. Spans are byte offsets, never UTF-16 units.
  - It emits INDENT, DEDENT and NEWLINE with VER04b's zero-width origins.
  - It keeps every VER04a and VER04b budget, ceiling and refusal kind: the source size,
    owned-buffer (`max_owned_bytes`; in TypeScript, the bytes of every copy the lexer makes),
    token count, indent depth and scan work limits, and the tab and inconsistent-dedent
    refusals.
- **Linear scanning.** The generator emits a scanner that runs in time linear in the input, or it
  refuses a token pattern it cannot prove linear. No backtracking `RegExp` is used for tokens.
- **Every limit `parser.rs` enforces is kept, and stays normative after it is removed.** They
  are:

  | Limit | Value |
  |---|---|
  | `MAX_FIELDS` | 32 |
  | `MAX_CTORS` | 256 |
  | `MAX_TUPLE` | 8 |
  | `MAX_PATTERN_DEPTH` | 8 |
  | `MAX_MACHINE_ROWS` | 64 |
  | `MAX_REFINES_ROWS` | 256 |
  | `MAX_CONTROL_PATHS` | 1024 |
  | `MAX_PATH_SEGMENTS` | 16 |

  So are the table-path rules of VER04j §5.2 (`valid_table_path`): the alphabet
  `[A-Za-z0-9_./-]`, at most `MAX_PATH_BYTES` = 256 bytes, no leading `/`, and no empty `.`,
  `..` or all-dot segment. A limit added to `parser.rs` before removal joins this list.
- **Typed AST.** Grammar rules carry AST-constructor annotations, a new grammar-tools DSL
  feature. Grammars that do not opt in are unaffected. For a grammar that opts into a typed AST,
  the parser backend refuses an unknown or missing annotation rather than dropping it.
  Annotations are identifiers from a closed set, and they are never spliced into the generated
  code as code. The emitted parser builds the same typed `WarrantFile` and
  `Expression` structures the hand-written parser produces for existing callers.

## 4. Grammar completeness

A `warrant-syntax-v2` corpus, called for by [VER04j §10.1](VER04j-warrant-v1-extensions.md#101-syntax-corpus), holds:

- one accepted case per construct;
- one refused case per refusal kind;
- every `.warrant` file in the repository, each labelled with the hand-written parser's verdict.

Each grammar addition lands with its corpus cases. The 43 files that the plain grammar accepts
but the Rust parser refuses must be refused by the validation pass.

## 5. Delivery

1. Land the design and links from VER04 §11, VER04c and VER04g.
2. Extend the grammar and tokens construct by construct with the v2 syntax
   corpus. Use the directed-graph contract as the first TypeScript pilot under
   [VER37 W1–W3](VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md#11-small-slices-in-order).
   Refresh the corpus baselines at the start of this work and retain the
   existing syntax and layout compatibility fixtures.
3. Implement per-rule code generation, the LL(k) check, budget counters,
   annotations and closed errors. Emit the TypeScript pilot from the shared
   grammar beside the current front ends. The Rust emitter can proceed on
   the shared generator and acceptance cases.
4. Implement the validation pass for each lane against its typed AST. Each
   check runs in linear or O(n log n) time. Duplicate names
   are found by sorting or hashing, never pairwise. Digit-length limits are applied before any
   numeric conversion, and any recursion is bounded by `max_depth`.
5. Run the differential gate (§6) for each consumer's supported entry points.
6. Once the relevant §6 checks pass, switch callers over, including the
   bundles in `warrant-compiler` and `test-bootstrap`. Remove the hand-written
   parsers after their callers have migrated and record the lessons.

### 5.1 TypeScript build and runtime boundary

1. At build time, read the tracked `warrant.tokens` and `warrant.grammar` pair
   and parse, validate, and cross-validate it. Run the generator's grammar
   admission checks before emitting code. Invalid grammars fail the build
   before any output is accepted.
2. Generate a TypeScript scanner that produces a token stream and per-rule
   parser functions that produce a typed AST. Preserve source spans,
   diagnostic codes, and budget checks.
   Track the generated sources and check byte-exact regeneration in CI.
   Type-check the generated output with the consumer's strict TypeScript
   configuration and bundle the compiled JavaScript.
3. At runtime, `warrant-compiler` and `test-bootstrap` pass Warrant source to
   the bundled front end through their existing entry points. The generated
   front end performs source admission, lexing and layout before parsing,
   and preserves each entry point's profile restrictions. The final validation pass
   precedes delivery of the AST to the consumer.

Exercise the built consumer in a clean directory with its packaged files and
fixtures. Warrant lexing and parsing must work there with only the compiled
front end and its declared runtime dependencies. Verify that the consumer's
entry point reaches the generated scanner and parser. A scratch bundle with
a generated module missing must fail the integration check. Retain the
current front ends as the differential references during this validation.

### 5.2 TypeScript byte-pattern compilation

The build-time token compiler lowers the literal and regular-expression
definitions in `warrant.tokens` to an ordered graph. Each operation consumes
one byte from a set, tries two successors in order without consuming a byte,
or accepts. The graph is input to TypeScript code emission. There is no
executable regular expression or grammar file in the generated scanner.

Literal definitions are nonempty ASCII strings. Regular expressions use
ASCII literals, ASCII ranges and negated byte classes, noncapturing groups,
concatenation, ordered `|`, greedy `?`, `*`, and `+`, and exact `{n}` repeats.
Escaping permits `\n`, `\r`, `\t`, and regular-expression punctuation. A
negated class is the complement over bytes 0–255. Unescaped class punctuation
is interpreted in its class context. A choice tries its leftmost alternative
first, and a greedy repetition tries another iteration before exiting. No
captures, assertions, flags, wildcard dots, arbitrary escape classes, lazy
quantifiers, or variable-count braces are admitted.

The build-time limits are 512 characters per pattern, 32 nested groups,
32 copies in an exact repeat, and 2,048 graph operations. A pattern that can
accept without consuming a byte, or that repeats a nullable operand, is
refused. Refusals identify a closed kind and the pattern offset without
echoing the pattern. Emission is deterministic and uses only admitted byte
ranges and numeric graph edges.

The whole-scanner backend still has to prove an input-linear work bound
across ordered token definitions. For example, `LONG = /a+b/` followed by
`SHORT = "a"` cannot restart `LONG` at every offset of an all-`a` input. The
backend must bound that work or refuse the combination at build time. The
backend also owns UTF-8 boundary preservation, the admission and layout
budgets, and the authored token-stream comparisons. The byte-pattern
compiler is tested against the sticky reference matcher for the canonical
definitions, including overlapping alternatives and malformed suffixes.

### 5.3 TypeScript token decisions

The byte-pattern compiler's ordered graphs feed an ahead-of-time
determinization step. A catalogue supplies definitions in the lexer's match
order. Starting at a byte offset, the machine keeps the ordered set of
paths that can still consume a byte. At the first accepting path, it records
that definition as a candidate and drops lower-priority paths. A later
acceptance on a surviving path replaces the candidate. When no path can
consume the next byte, the latest candidate is the match, if there was one.
This keeps the first successful definition and its own alternative and
quantifier order. A shorter match in an earlier definition can win.

Determinization admits 1–128 definitions and at most 8,192 input graph
operations, 1,024 deterministic states, and 4,194,304 visits to graph
operations or byte ranges during construction. Successor states and byte
ranges are emitted in deterministic order. The generated TypeScript exports
the initial state, the acceptance decision for a state, and a transition
function that consumes one byte. Acceptance identifies a definition by its
catalogue index. A failed transition or absent acceptance returns `-1`.

The state machine recognises a match at one position. The document scanner
uses it under the whole-input scan-work, UTF-8, and layout rules in §3 and
§5.2. In particular, a checkpoint can precede the last examined byte. The
document scanner must account for any replay after that checkpoint before
the generated front end replaces either reference.

### 5.4 Generated raw layout capture

The default definitions in `warrant.tokens` remain the syntax catalogue.
The `layout_capture` group supplies the raw layout catalogue's word, number,
quoted, and two additional punctuation shapes. It is selected only by the
layout generator. The generated capture order is the shared skip patterns,
the raw group, and the default literal definitions. Both catalogues are
generated at build time from the same `.tokens` file.

Raw capture preserves the malformed literal extents observed by VER04b:
an opened byte or text spelling can extend to a physical line end, and a
lowercase `0x` opener groups the following ASCII alphanumerics. A dotted
name is captured as words and punctuation. There is no syntax acceptance
implied by these spans. The strict syntax catalogue and protected validation
provide the eventual refusal kinds and locations. Unmatched raw bytes form
one symbol per admitted UTF-8 scalar.

For capture, the generator calculates the longest non-accepting transition
path after a checkpoint. It refuses any reachable non-accepting cycle after
an acceptance. A generated replay bound counts successfully examined bytes
beyond the last checkpoint. In this raw catalogue, replay starts only on an
`i` or `u` after an accepted number. The next raw word consumes the entire
replayed prefix, including any suffix digit. Tests check this property on
the emitted transitions. Every replay byte is charged at most once, and
the first input byte cannot be replayed. For nonempty input of length `n`,
layout charges `n` for finding physical lines, at most `n + 1` for line and
token dispatch, and at most `n - 1` for replay. The `3n` ceiling therefore
covers raw capture without widening the limit. The raw capture result is
verified against every authored `warrant-layout-v1` outcome, including
malformed spellings and original-byte origins.

## 6. Acceptance

- **Same verdicts.** Compare every `.warrant` file in the repository and every
  v2 corpus case per entry point and lane. Preserve observable diagnostics
  on refusal and compare accepted ASTs after normalizing representation.
  - Rust compares `parse_document` and `parse_hardware_document` with their
    respective entry points in `parser.rs`.
  - TypeScript compares each existing entry point with its own parser on
    the existing surface and uses the Rust reference for equivalent admitted
    pure-language syntax. Use the relevant contract spec and reviewed corpus
    expectations for new syntax. Algorithm, hardware and machine documents
    are refusal cases. Cover unsupported header precedence with a tokenizable
    body that would otherwise cause a syntax error.
- **TypeScript parses everything its lanes admit.** The TypeScript parser accepts every file
  that is not a negative fixture and not in a lane it refuses. Today that is the documents
  `parse_document` accepts **that carry no `profile` clause**. Algorithm-profile documents are
  refused in TypeScript, as VER04w §9.3 requires, even though `parse_document` accepts them. The
  count is measured when the gate is built. As TypeScript gains lanes, they join through their
  own named entries.
- **Hostile shapes.** Adversarial cases are refused at exactly one past each limit, and accepted
  at the limit:
  - depth (call and tree), nodes and work;
  - token count, indent depth and scan work;
  - every limit in the §3 list.

  Each table-path rule has its own refused case. In Rust they run on a 2 MiB
  thread stack in a debug build. In TypeScript they must never surface a `RangeError`.
- **Every check can fail.** Mutation tests catch a removed depth check, grammar
  rule or refusal. A grammar with a zero-consumption cycle or a nullable
  repetition is rejected at generation time.
- **Byte-exact regeneration.** Regenerating every language's output reproduces the committed
  bytes.

### 6.1 TypeScript package verification

Run the normal BUILD, type check, and tests independently for
[`grammar-tools`](../packages/typescript/grammar-tools/BUILD),
[`lexer`](../packages/typescript/lexer/BUILD), and
[`parser`](../packages/typescript/parser/BUILD), as well as for the generated
front end and each Warrant consumer that will adopt it. Keep the existing
package suites and add regression coverage at the layer where behavior
changes.

| Target | Required evidence |
| --- | --- |
| Grammar authoring and code generation | Accepted and refused token and parser grammars, including undefined references, unsupported annotations and the progress and lookahead checks in §3. Tests verify deterministic emission, declared output files, and strict compilation. A changed grammar or altered generated file triggers the regeneration check. |
| Lexer and generated scanner | Golden token streams cover ordered overlapping matches, aliases, skipping, layout and EOF. Check accepted and refused source bytes, original byte spans, and scanning limits where the lexer owns those checks. |
| Parser and generated parser | Golden ASTs and refusals cover alternatives, repetition, complete-input consumption, and original spans. Check header refusal precedence and depth, work and node limits at the responsible layer. |
| Warrant consumer | Run the §6 differential corpus through the production entry point with the packaged modules. Check lane-specific verdicts, ASTs and diagnostics, then run the consumer's normal tests. |

Use reproducible property and fuzz cases for the input surfaces each
component owns, including grammar source at generation time and Warrant
source at runtime. Record seeds, budgets, coverage, and expected refusal
classes. A failing run must identify the affected package and boundary.
Reports include line and branch coverage separately. For a publishable
TypeScript artifact, apply the existing
[VER31d release evidence](VER31d-typescript-contract-package-releases.md#42-f2-and-f5-the-release-bar)
to the shipped packages and the qualified inlined closure as applicable.

Advance a Warrant consumer to the generated TypeScript front end after the
package checks, regeneration, packaged-consumer check, and per-entry-point
differential runs all pass. Attach results to the exact grammar inputs and
generator revision that produced the bundled code.

## 7. Consumers

The owner also asked that a Warrant file define a package's interface, and that the contract
tests be generated from it: "all that engineers have to do is provide an implementation and we
will run the tests and point out all the things that failed". That generator is specified
separately. It needs this spec's typed AST in TypeScript as its input, so this spec comes first.
