# Changelog — twig-parser

## Unreleased — `twig-spec-dump` without `serde_json`

### Changed

- `twig-spec-dump` writes its JSON with `grammar_tools`'
  `LanguageSpec::to_json_pretty`, and the crate no longer depends on
  `serde_json`. The output is byte-identical (A8, issue #22231).

## Unreleased — #18474 security review: name, token and generated-name budgets

### Added

- **`src/budgets.rs`**, budgets every Twig consumer inherits because they
  all go through this crate:
  - `MAX_NAME_BYTES` (256): every `NAME` token, checked in `parse_to_ast`
    and `create_twig_parser` before the grammar parser runs, and exposed as
    `check_name_token` for consumers of hand-built trees. The longest name
    in the repo's Twig is 33 bytes.
  - `MAX_TOKENS` (2²⁰): the lexer's output, checked before the grammar
    parser builds a tree. That bounds the parser's peak memory for source
    that skipped the compiler's 1 MiB source budget (an LSP buffer, a direct
    `parse_to_ast` caller), and it matches the compiler's CST-items budget.
  - `MAX_GENERATED_NAME_BYTES` (1 MiB): the predicate and accessor names
    records and unions make the toolchain invent,
    `(|name| + 1) + Σ (|name| + 1 + |field|)` (`generated_name_bytes`),
    summed over the program by `extract_program` (`check_generated_names`)
    and by each consumer that invents them (`GeneratedNameBudget`), before
    one is formatted. The repo's most record-heavy file generates 467 bytes.

### Fixed

- **A long record name made every consumer allocate name length × field
  count bytes.** With no name limit, a 512 KB record name and about 58,000
  three-letter fields fit in about 1 MiB of source and made the IR
  compiler's pre-pass and the type checker's `register_record` each format
  about 30 GB of accessor names, before any instruction budget counted.
  Both are now refused here, by arithmetic.

### Tests

- `tests/budgets.rs`: a 256-byte name parses and 257 is refused at the
  name; the review's 512 KB record name; names in every position (quoted
  symbols, fields, `let`) but not strings; exactly `MAX_TOKENS` passes the
  check and one more is refused before parsing; generated names at exactly
  1 MiB extract and one byte more is refused at the record; union variants
  are charged the same way; the formula matches the names made.

## [0.7.0] — 2026-07-14

### Fixed — recursion-depth guard on the GrammarParser itself (second layer of defense)

`create_twig_parser_from_tokens` (and thus `create_twig_parser`) built its
`GrammarParser` with no recursion-depth cap. This crate already has a
`check_paren_depth`/`MAX_PAREN_DEPTH` (64) pre-scan that rejects excessive
LPAREN nesting before the parser runs, but **only `parse_to_ast`/`parse`
call it** — `create_twig_parser`/`create_twig_parser_from_tokens` are
public entry points (documented for LSP-style callers that already have a
token stream) that bypass the pre-scan entirely, so a caller invoking them
directly with adversarial tokens could still hit the same
native-stack-overflow DoS the pre-scan was meant to close.

Both of this grammar's independent recursive shapes were measured (binary
search, uncapped parser, the true default per-test-thread stack — no
`RUST_MIN_STACK` override, no explicit `Builder::stack_size`, bypassing
`check_paren_depth` to measure the parser's own floor): paren-application
nesting (`expr -> compound -> apply -> expr`) safe through 280
rule-frames, crashes at 290; type-annotation nesting (the *binding*, lower
floor) safe through 170, crashes at 180. Added `MAX_RULE_DEPTH = 120` —
about 29% below the binding floor — and wired it into
`create_twig_parser_from_tokens` via `.with_max_depth(...)`.

Note this cap is more conservative than `MAX_PAREN_DEPTH` for the
paren-application shape specifically (accepts ~38 real nesting levels vs.
`MAX_PAREN_DEPTH`'s 64) — both ceilings remain far beyond any hand-written
Twig program's real nesting (single-digit-deep, per `MAX_PAREN_DEPTH`'s
own doc comment), so this has no practical effect on legitimate input.

- Added `MAX_RULE_DEPTH: usize = 120` and wired it into
  `create_twig_parser_from_tokens`.
- 6 new regression tests (3 per independent recursive shape), calling
  `create_twig_parser_from_tokens` directly (bypassing `check_paren_depth`)
  so they exercise the new guard specifically: deep adversarial input on
  an enlarged-stack thread returns a clean `Err`, input at the measured
  real-nesting boundary (38 levels for paren-application, 117 for
  type-annotation) still parses while one level past it doesn't, and the
  cap trips before the native stack would overflow even on a
  default-stack thread.

## [0.6.0] — 2026-05-14 — LANG51 string literals + LANG52 let*

### Added

#### LANG51: `StrLit` AST node and STRING grammar rule

- **`pub struct StrLit { value: String, line, column }`** — new AST node representing a
  string literal.  The `value` field contains the decoded string content (escape sequences
  already processed by the GrammarLexer before the token reaches the extractor).
- **`Expr::StrLit(StrLit)`** — new variant in the `Expr` enum; `Expr::pos()` covers it.
- **Grammar**: `atom = STRING | INTEGER | ...` — the STRING token (regex `/"([^"\]|\.)*"/`)
  precedes INTEGER so the lexer matches double-quoted strings first.
- **`extract_atom`**: `"STRING"` case calls `tok.value.clone()` directly; the GrammarLexer's
  `process_escapes` already strips surrounding quotes and decodes `
`, `	`, `\`, `\"`.
- **`type_decls.rs`**: `Expr::StrLit(_) => KindDecl::Str` — string literals have kind `Str`.
- `lib.rs` re-exports `StrLit`.

#### LANG52: `LetStar` AST node and `let*` grammar rule

- **`pub struct LetStar { bindings: Vec<(String, Expr)>, body: Vec<Expr>, line, column }`** —
  sequential `let*` bindings; each binding's RHS is evaluated in a scope extended by all
  prior binding names (unlike `let` where all RHS expressions see only the outer scope).
- **`Expr::LetStar(LetStar)`** — new variant; `Expr::pos()` covers it.
- **Grammar**: `let_star_form` rule added to `compound`; `let*` promoted to a keyword so the
  lexer wins over the `NAME` pattern (asterisk is valid in a NAME).
- **`extract_let_star`**: walks child nodes; requires at least one body expression.
- **`type_decls.rs`**: `Expr::LetStar(_)` added to the `Any` fallback arm.
- `lib.rs` re-exports `LetStar`.

### Note on version numbering

0.5.0 was the planned standalone LANG51 release; both LANG51 and LANG52 land here as 0.6.0
since LANG52 depends on LANG51 and they ship together.

## [0.4.0] — 2026-05-14 — LANG48 TW05-A typed syntax

### Added

New AST nodes for the TW05-A bootstrap stage (parse typed Twig syntax;
erase annotations to dynamic IIR; type checking deferred to TW05-B/C).

#### Module metadata

- `TypedMode` enum (`Off`, `Lenient`, `Strict`) — the `(typed …)` clause.
- `ModuleInfo { name, typed_mode, exports, imports }` — extracted from
  `(module name (typed …) (export …) (import …))` preamble.
- `Program::module_info: Option<ModuleInfo>` — populated when source starts
  with a `(module …)` form.

#### Type expressions

- `TypeExpr` enum (`Name(String)`, `Int(i64)`, `List(Vec<TypeExpr>)`) — a
  typed representation of raw type annotation S-expressions, used internally
  by `extract_type_annotation` to pattern-match LANG23 shapes against the
  recursive LANG48 grammar.
- `TypeAnnotation::Opaque(TypeExpr)` — catch-all variant for type expressions
  that don't map to a LANG23 shape.  The compiler erases these to `Any`.
- `TypeAnnotation` and `TypeExpr` both re-exported from `lib.rs`.

#### Record and union type declarations

- `RecordField { name, type_annotation }` — a named typed field.
- `RecordDef { name, fields, line, column }` — `(record Name (field : T) …)`.
  The AST compiler erases this to constructor + accessors + predicate functions.
- `UnionVariant { name, fields }` — one tagged variant.
- `UnionDef { name, variants, line, column }` — `(union Name (Variant …) …)`.
  Each variant gets a zero-based integer tag.
- `Form::RecordDef(RecordDef)` and `Form::UnionDef(UnionDef)` — top-level forms.
- `Form::TypeAlias(TypeAlias)` — `(type Name type_expr)`; no-op in TW05-A.
- All new `Form` variants and struct types re-exported from `lib.rs`.

#### Pattern-matching

- `MatchPat` enum: `Variant { name, bindings }`, `Binding(String)`, `Wildcard`.
- `MatchArm { pat, body }` — one arm in a `(match …)` expression.
- `Match { scrutinee, arms, line, column }` — `(match expr arm+)` expression.
- `Expr::Match(Match)` — new expression variant.
- All re-exported from `lib.rs`.

### Changed

- `extract_type_annotation` rewritten to use a TypeExpr-first approach:
  convert the recursive LANG48 grammar node to a `TypeExpr` tree, then
  pattern-match LANG23 shapes on the typed tree.  This fixes `(Int lo hi)`
  and `(Member int (vals…))` annotations silently falling through to
  `Opaque` under the new recursive grammar.
- Grammar: `type_annotation` made fully recursive (all children are
  `type_annotation` sub-nodes rather than NAME/INTEGER tokens).  See
  `code/grammars/twig.grammar`.
- Grammar: new keywords `typed`, `type`, `record`, `union`, `match` added
  to `code/grammars/twig.tokens` (using `#` comment syntax, not `;`).
- `ast_extract.rs`: adds extractors for module forms, type aliases, record
  defs, union defs, and match expressions.

### Tests added (56 total, up from 31)

- Module form parsing (typed off/lenient/strict, exports, imports).
- Type alias round-trips.
- Record and union definition parsing.
- Match expression parsing (variant, binding, wildcard arms).
- Type annotation round-trips for all LANG23 shapes via the new
  TypeExpr-first path.

---

## [0.3.0] — LS04 spec dump

### Added
- New binary `twig-spec-dump` (`bin/twig_spec_dump.rs`) — emits Twig's
  `LanguageSpec` v1 JSON document for downstream editor tooling
  (VS Code extension generator, treesitter wrappers, syntax-highlight
  generators).
- The binary uses the build-time-compiled lexer and parser grammars
  baked into `twig-lexer` and `twig-parser` rlibs — no runtime file
  I/O, no dependency on `code/grammars/twig.tokens` or
  `code/grammars/twig.grammar` being present at runtime.
- `serde_json` dependency added for pretty-printing JSON output.

## [0.2.0] — 2026-05-04

### Added (LANG23 PR 23-E — refinement type annotation syntax)

- `TypeAnnotation` enum (`src/ast_nodes.rs`): bridges parsed Twig annotation
  syntax to `lang-refined-types::RefinedType`.  Variants:
  - `UnrefinedInt` — bare `int` annotation
  - `UnrefinedBool` — bare `bool` annotation
  - `Any` — bare `any` annotation
  - `RangeInt { lo, hi }` — `(Int lo hi)` ≡ `lo ≤ x < hi`
  - `MembershipInt { values }` — `(Member int (v0 v1 ...))` membership set
- `Lambda` extended with `param_annotations: Vec<Option<TypeAnnotation>>` and
  `return_annotation: Option<TypeAnnotation>` (lockstep with `params`; default
  empty/`None` so all pre-LANG23 callers continue to compile without changes).
- `Define` extended with `type_annotation: Option<TypeAnnotation>` for annotated
  value bindings (`(define x : (Int 0 128) val)`).
- `twig.grammar` extended with three new productions:
  - `name_or_signature` — now supports typed params and optional `ARROW type_annotation`
  - `typed_param` — bare `NAME` or `(NAME COLON type_annotation)`
  - `type_annotation` — `NAME` | `(Int lo hi)` | `(Member int (vals...))`
- `ast_extract.rs` additions:
  - `extract_type_annotation(node)` — lowers a `type_annotation` grammar node
    into a `TypeAnnotation` variant.
  - `extract_fn_signature(sig_node)` — extracts fn name, param names, per-param
    annotations, and optional return annotation from a `name_or_signature` CST node.
  - `extract_typed_param(node)` — handles bare-NAME and annotated params.
  - `extract_define` updated to handle annotated function defines and annotated
    value bindings.
  - `extract_lambda` updated to carry lockstep `param_annotations` (all `None`
    for anonymous lambdas, preserving the invariant that `len(param_annotations)
    == len(params)`).
- `TypeAnnotation` re-exported from `lib.rs`.

### Fixed

- Return-type arrow (`->`) now lexes as a dedicated `ARROW` token (defined in
  `twig.tokens` before the `NAME` pattern).  Previously `->` matched `NAME` and
  was consumed by the `{ typed_param }` repetition before the optional return
  annotation could be parsed, causing "Expected COLON, got '0'" errors on any
  function with a `-> TypeAnnotation` return type.

## [0.1.1] — 2026-05-04

Security hardening — parse-time cap for membership-set cardinality.

### Added

- **`MAX_MEMBERSHIP_INT_VALUES = 256`** public constant.  LANG23 PR 23-E
  introduces `TypeAnnotation::MembershipInt { values }` which is lowered to
  an Or-of-Eq predicate by `constraint-core`.  Each value becomes one CNF
  clause in the SAT tactic; an uncapped list of 10 000+ values would blow
  the CNF budget added in `constraint-core` 0.1.1 and could stress the LIA
  tactic equally.  This constant is the canonical upper limit; PR 23-E's
  `extract_type_annotation` calls `check_membership_int_count` (below) to
  enforce it at parse time, before any lowering occurs.

- **`check_membership_int_count(count, line, column) -> Result<(), TwigParseError>`**
  public helper.  Returns `Err` with a descriptive message when `count`
  exceeds `MAX_MEMBERSHIP_INT_VALUES`.  Re-exported from the crate root
  alongside `MAX_MEMBERSHIP_INT_VALUES`.

## [0.1.0] — 2026-04-29

### Added

- Initial Rust implementation of the Twig parser (TW00).
- Thin wrapper around the generic [`parser::grammar_parser::GrammarParser`](../parser),
  driven by `code/grammars/twig.grammar` — the canonical Twig parser
  grammar shared with the Python implementation.
- Public entries:
  - `parse(source) -> Result<Program, TwigParseError>` — lex + grammar-parse
    + extract typed AST in one call.
  - `parse_to_ast(source) -> Result<GrammarASTNode, TwigParseError>` —
    stop at the generic AST tree.
  - `create_twig_parser(source) -> GrammarParser` — for callers that
    want the parser object (tracing, alternative entry rules).
  - `create_twig_parser_from_tokens(tokens) -> GrammarParser` — pre-tokenised
    input for LSP-style flows.
- Typed AST: `Program`, `Form`, `Define`, `Expr` (with `IntLit`,
  `BoolLit`, `NilLit`, `SymLit`, `VarRef`, `If`, `Let`, `Begin`,
  `Lambda`, `Apply` variants).
- `ast_extract` module walks the generic `GrammarASTNode` tree → typed
  AST.  Mirrors the Python package's `ast_extract.py`.
- Define-sugar lowering at extraction time: `(define (f x) body+)` →
  `Define { name: "f", expr: Lambda { params: ["x"], body } }`.
- Both quote forms (`'foo` and `(quote foo)`) collapse to a single
  `SymLit { name: "foo" }`.
- Source-position tracking on every AST node (1-indexed `line` /
  `column`), propagated from the underlying tokens.
- `TwigParseError { message, line, column }` with
  `From<GrammarParseError>` so grammar errors propagate transparently.
- **Stack-overflow defence** — `MAX_PAREN_DEPTH = 64` cap pre-scans
  the token stream and rejects deeply-nested untrusted input before
  invoking the recursive `GrammarParser`.  Without this cap a
  pathological source like `(((...)))` with thousands of opens would
  abort the process via OS thread stack-overflow (Rust does not catch
  stack overflow).
- `MAX_AST_DEPTH = 256` cap in the extractor bounds recursion when
  callers bypass `parse()` and feed in a hand-built AST.
- 31 unit tests covering every form, sugar lowering, position
  tracking, depth cap, and error paths.
