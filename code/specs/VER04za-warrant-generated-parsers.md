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
text. And grammar-tools emits grammar *data*, never parser code.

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

## 7. Consumers

The owner also asked that a Warrant file define a package's interface, and that the contract
tests be generated from it: "all that engineers have to do is provide an implementation and we
will run the tests and point out all the things that failed". That generator is specified
separately. It needs this spec's typed AST in TypeScript as its input, so this spec comes first.
