# LANG84 — Grammar-driven, release-versioned language frontends

**Status:** Draft, 2026-10-20. Umbrella contract for every IIR frontend.
LANG84 sits under LANG78 and generalizes LANG82's per-release grammar rule to
every language. It depends on LANG83, which defines the IIR operations that
frontends emit and backends lower.

## Goal

In the owner's words:

> "we should be using tokens and grammar files. ... go from simply defining a
> tokens and grammar file and we should get everything from lexer, parser and
> then ... AOT, JVM, CLR, WASM, etc working".

> "I am happy to write a custom IIR compiler for each. But the input to that
> IIR compiler is the parsed input that is generated from a parser that takes
> in grammar and tokens file".

> "we need to support from the earliest version of every language. From 1.0
> all the way to the end." The release unit is "every tagged release", as in
> Perl's 776-row inventory.

The following rulings are binding. LANG84 turns them into a checkable contract:

1. **No declarative lowering DSL.** There are no `.lower` files. Each language
   has one hand-written IIR compiler. Its only input is the parse tree produced
   by the generic grammar-driven lexer and parser from `<lang><release>.tokens`
   and `<lang><release>.grammar`.
2. **Hand-written lexers are not allowed.** Ruby's lexer is ported to
   `ruby<release>.tokens`. Small Rust pre- and post-tokenize hooks around
   `GrammarLexer` are allowed (see [Allowed hooks](#c3-allowed-hooks)).
3. **The IIR compiler walks the parse tree.** No hand-written code may convert
   the CST into an owned typed AST before IIR compilation. Twig, McCarthy Lisp
   and JavaScript are rewritten to consume `GrammarASTNode` directly.
4. **Every tagged release of every language is covered.** Grammars are written
   earliest release first, the same practice as LANG82. IIR compilers pick up
   each release once its grammar lands.
5. **There is no portable runtime.** Frontends emit LANG83 registry operations,
   and every backend lowers those operations to its own instructions.
6. **The IIR names no source language.** Registry ops, builtins and trap kinds
   are low-level and language-neutral. The IIR compiler turns a language's
   rules into those ops, as Python's `repr` layout and Lisp truthiness both
   are; when the code is long it is a function the compiler emits into its
   own module. See LANG83 "PR7 — language neutrality".

## Pipeline

```text
code/grammars/<lang>/<lang><release>.tokens ─┐
code/grammars/<lang>/<lang><release>.grammar ─┤  (compiled into _grammar.rs,
                                              │   deduplicated by content)
source ──► [allowed pre-tokenize hooks] ──► GrammarLexer ──► [allowed post-tokenize hooks]
       ──► GrammarParser ──► GrammarASTNode (CST)
       ──► <lang>-iir-compiler (hand-written; walks the CST; reads a ReleaseProfile)
       ──► IIRModule using LANG83 registry ops
       ──► lang_aot::check_module_for(backend)   (LANG83 compile-time refusal)
       ──► x86_64 | aarch64 | LLVM | WASM | JVM | CLR | BEAM | vm-core | JIT
           (each backend lowers every op to its own instructions)
```

Semantic IR is not a stage in this pipeline (LANG78). A host interpreter may
serve as an oracle. It never executes a compiled program.

## Relationship to other specs

| Spec | Relationship |
| --- | --- |
| LANG78 | Umbrella for the dynamic-language frontends. LANG84 is its frontend contract and applies to every language, not only the four in LANG78. |
| LANG79–LANG81 | Executable pilots. Their subsets become the first named subsets (`py-float-print`, `rb-int-puts`, `pl-int-print`) in the release status model. |
| LANG82 | Perl's per-release grammar line. LANG84 generalizes its rules (materialized pair per release, no aliases, partial pairs labelled, source evidence) to every language and extends its `releases.csv` schema. |
| LANG83 | The operation vocabulary. A frontend may emit only registry ops and builtins, plus pre-registry IIR the registry does not gate. A backend lowers each op or refuses it at compile time. |
| F04, F10 | Lexer pattern groups and declarative mode transitions. LANG84's [grammar-tools extensions](#grammar-tools-capability-extensions) extend the same table-driven engine. |
| lexer-parser-hooks.md | Defines pre/post hook signatures. LANG84 restricts which hooks an IIR frontend may register. |
| PREP01 | Generic source preprocessor (MacroOct, MacroNib). See [Preprocessor dialects](#preprocessor-dialects). |
| compiled-grammars.md | `_grammar.rs` generation. LANG84 drives the version list from `releases.csv` and adds content deduplication. |
| RS01 | Versioned Rust grammars, 0.1 to today. Adds an edition axis, two Rust C3 hooks, a macro expander under the preprocessor-dialect exception, `semantic-copy` evidence and a value-first order. See [Amendment RS01](#amendment-rs01-2026-11-12-rust-editions-hooks-expander-copies-and-order). |

## The Frontend Contract

The words MUST, MUST NOT, SHOULD and MAY are normative. "Frontend" means the
`<lang>-lexer`, `<lang>-parser` and `<lang>-iir-compiler` crates of one
language, plus that language's arm in `lang-aot`.

### C1. Allowed inputs

1. A frontend MUST obtain tokens only from `lexer::GrammarLexer` running over
   the compiled `TokenGrammar` of exactly one inventory release. Token
   transforms are permitted only through the hooks in C3.
2. A frontend MUST obtain its tree only from `parser::GrammarParser` running
   over the compiled `ParserGrammar` of that same release.
3. The IIR compiler's inputs are the `GrammarASTNode` root, the selected
   release ID, that release's `ReleaseProfile` (static data, see
   [Release profiles](#release-profiles)), the module name, and a
   `FrontendBudgets` value. Nothing else.
4. The IIR compiler MAY decode the value of a single token: digits to an
   integer, escape sequences in a string token, a heredoc dedent already
   delimited by the lexer. It MUST NOT split a token into further syntactic
   tokens. It MUST NOT re-scan source text, and it MUST NOT re-parse a token
   sequence.
5. The IIR compiler MUST dispatch on the **effective token type**
   (`type_name` or `type_`), never on spelling alone. A string token that spells
   `puts` is not a callee (LANG80 lesson).
6. The compiler MAY use **borrowed CST views**: thin accessor types tied to the
   lifetime of a `GrammarASTNode`, such as `struct IfView<'a>(&'a GrammarASTNode)`
   with `fn cond(&self) -> ExprView<'a>`. They MAY be hand-written or generated
   from the `.grammar`. A view MUST NOT allocate an owned tree, re-associate
   operators, fold repetitions into nested boxes, or desugar. Each accessor maps
   onto one grammar rule's children in O(1) or O(children).
7. Analysis passes the compiler needs, such as free variables, type
   annotations and arity, MUST run over the CST as well. They MAY produce
   **side tables** keyed by CST node identity (rule name plus start/end span)
   instead of a second tree.

### C2. Forbidden

A frontend on the IIR path MUST NOT contain any of the following:

- **Hand-written lexers.** No code may scan source characters to produce tokens
  beyond the C3 hooks. A TOML or other state machine interpreted by
  language-specific Rust action code counts as a hand-written lexer, which
  rules out the current `ruby-lexer` design.
- **Hand-written parsers.** No recursive descent, precedence climbing,
  Pratt parsing or retry loop over tokens outside `GrammarParser`. That
  includes a mini-parser inside the IIR compiler that walks a flat token list
  with its own precedence. Precedence and associativity belong in the
  `.grammar`.
- **Typed lifts.** No conversion of `GrammarASTNode` into an owned
  language-specific AST (`twig_parser::Program`, `Vec<LispExpr>`,
  `javascript_ast::Program`) that is then compiled. Such ASTs MAY remain for
  other consumers (twigc tooling, closurec, LSP), but not on the IIR path.
- **Runtime grammar mutation.** No editing of a compiled grammar before use,
  such as `grammar.definitions.retain(|r| r.name != "REGEX")` in
  `tokenize_javascript_division_only` (deleted in phase 6a). A different
  lexical behaviour needs a different grammar construct or a different
  release pair, never surgery.
- **Structural post-parse hooks.** `GrammarParser::add_post_parse` and other
  tree-rewriting hooks MUST NOT be registered on the IIR path.
- **Version comparisons in the compiler.** The IIR compiler MUST NOT parse,
  order or compare release IDs (`if version >= "2.7"`). It branches only on CST
  shape and `ReleaseProfile` fields. A CI grep check enforces this, with an
  allow-list limited to the release-resolution module.
- **Portable-runtime helpers** (LANG83). No shared library of IIR helper
  functions, and no helper that stands in for an operation a backend should
  lower. No language-named builtins that duplicate a registry op:
  `rb_int_div` becomes `i64_div_floor` and `rb_puts_int` becomes
  `print_i64`. A function the compiler emits into its own module to express
  its language's rule from registry ops is allowed; Dartmouth BASIC's print
  helpers are an example. This is what C2 "Language-specific IIR" requires
  (amended by LANG83 PR7).
- **Language-specific IIR.** A frontend MUST NOT emit, and MUST NOT ask
  LANG83 to add, an op, builtin or trap kind that carries one language's
  semantics. That covers a language's name (`write_f64_py`), its layout
  rule (Python `repr`, JavaScript `Number::toString`), its coercion (Lisp
  truthiness) and its error class (`ReferenceError`). The IIR is low-level
  and neutral, and the **IIR compiler** translates language semantics into
  neutral ops. LANG83 "PR7 — language neutrality" holds the audit of
  existing violations and the plan that removes them.

### C3. Allowed hooks

A frontend MAY register these hooks:

- `GrammarLexer::add_pre_tokenize` (`String → String`)
- `GrammarLexer::add_post_tokenize` (`Vec<Token> → Vec<Token>`)
- `GrammarParser::add_pre_parse` (`Vec<Token> → Vec<Token>`)

Every registered hook must meet all of the following criteria. Together they
define "small":

1. **Pure and deterministic**, as in lexer-parser-hooks.md principle 1. A hook
   cannot see parser state. The [feedback channel](#e7-goal-directed-lexing-parserlexer-feedback-and-binding-predicates)
   exists for parser-dependent decisions.
2. **Linear time and O(input) memory.** It has no input-dependent recursion
   depth and makes one pass, or a bounded constant number of passes.
3. **Bounded scope.** It handles one fixed, documented concern that the
   grammar formats cannot yet express, such as fixed-column layout, physical
   line-number relabelling, a single comment convention, or newline
   significance inside brackets. It MUST NOT recognize the language's general
   token set.
4. **Size.** At most 200 non-test, non-comment Rust lines per hook, and at
   most 400 such lines across all hooks of one language.
5. **Registered and justified.** Each hook is listed in the table below, with
   the grammar-tools extension that would replace it, if one exists. A new hook
   needs a LANG84 amendment to this table.
6. **Tested.** Positive and negative probes, including hostile-size input
   within the source budget.

| Language | Hook | Stage | Replaceable by |
| --- | --- | --- | --- |
| COBOL-60 | `strip_cobol_columns` | pre-tokenize | E1 column guards (optional) |
| Dartmouth BASIC | `relabel_line_numbers`, `suppress_rem_content` | post-tokenize | none planned; stays a hook |
| Derive, Wolfram | `drop_bracketed_newlines` | post-tokenize | E3 depth-conditional skip |
| Rust (RS01 amendment) | `rust_block_comments`: drops the tokens of a nested non-doc block comment (depth tracked by an F10 group) and plain line comments, and marks the next token as spaced | post-tokenize | RS01 X1 nested delimited scanner |
| Rust (RS01 amendment) | `rust_strip_shebang`: blanks line 1 when `#!` is not followed, after whitespace and non-doc comments, by `[` | pre-tokenize | RS01 X3 shebang guard |

The hooks listed in the table above are compliant today. When an extension
that replaces a hook lands, the hook SHOULD be removed in a follow-up PR, but
replacing it is not mandatory.

### C4. Release selection and no silent fallback

1. Every compile resolves to **exactly one** release ID from the language's
   `releases.csv`. The resolved ID is recorded in the produced `IIRModule`
   (new `release: Option<String>` field, added by the PR that introduces
   `compile_source_to_iir_at`). It also appears in every diagnostic.
2. An unknown release ID is a typed error (`UnknownRelease`) that lists up to
   five inventory IDs sharing the longest prefix.
3. A known release whose grammar is `pending`, or whose release subsets do not
   include the program's constructs, is a typed error
   (`ReleaseNotAvailable { stage }` or `Unsupported { release, .. }`). The
   frontend MUST NOT substitute a neighbouring release, the unversioned pair,
   or a "closest" grammar.
4. When the caller names no release, the language's `DEFAULT_RELEASE` constant
   applies. It is an exact inventory ID declared in the frontend crate. CI
   asserts that it is a row with a non-empty `iir_status`. The API takes
   `Option<&str>`, and an empty string is an error, not a default. Today
   `python-parser` silently maps `""` to its default; that mapping MUST NOT be
   reachable from the IIR path.
5. Once a language has a versioned pair covering the IIR subset, the IIR path
   MUST NOT use the unversioned `<lang>.tokens`/`<lang>.grammar`. The
   unversioned pair MAY remain for non-IIR consumers until they migrate.
6. For a language with an edition axis (Rust), the key is (release, edition)
   and no edition is ever defaulted. See
   [Amendment RS01, R1](#r1-the-edition-axis). *(Added by RS01.)*

### C5. Budgets for untrusted input

Source programs are untrusted. Grammar files are trusted repository inputs,
validated at generation time. Every frontend MUST enforce a
`FrontendBudgets` value with these defaults, which trusted callers may raise:

| Budget | Default | Enforced at |
| --- | --- | --- |
| Source bytes | 64 KiB (current pilots), up to 16 MiB for trusted callers | before lexing; file runners bound while reading |
| Parser rule depth | measured per language (e.g. Python 190) | `GrammarParser::with_max_depth`, which is required because the default is `usize::MAX` |
| CST nodes and tokens | 16,384 for caller-supplied trees; source-derived trees are bounded by tokens | direct-AST entry points before lowering |
| Text in a caller-supplied CST | 1 MiB aggregate; 64 KiB per field | direct-AST entry points |
| Compiler traversal depth | ≤ parser depth cap; iterative where unbounded by the grammar | IIR compiler |
| Flat operator spine | 512 | before any allocation that folds a repetition (lesson: *check flat operator spines…*) |
| IIR instructions | 1,000,000 | IIR compiler |
| Registers per lowered function | the target VM's frame limit: vm-core's `VMFrame::MAX_FRAME_REGISTERS` (65,536), referenced, not restated; counted as the VM counts them (parameters + distinct non-parameter `dest`s) | IIR compiler, as it emits (Python and Ruby release paths since #18419; Python's LANG79 float pilot runs the vm-core backstop since #18475; Twig per finished function since #18474) |
| VM steps for a runner's module | derived from the module (Python: `len(main) + 1` + 1,024 per float print; Ruby: `len(main) + 1`), never a flat ceiling | the language's `run_module` (Ruby since #18475) |
| Lexer group/pair stack (E2) | 256 frames | lexer |
| Captured slot length (E4) | 256 bytes | lexer |
| Pending deferred bodies (E5) | 64 per line, 4,096 total | lexer |
| Goal-directed lex calls (E7) | 2 × source bytes + 1,024 | lexer/parser |
| Binding log (E7) | ≤ token count; scope depth ≤ parser depth cap | parser |
| Source bytes, legacy hand-written `ruby-lexer` (non-IIR callers) | 1 MiB (`MAX_SOURCE_BYTES`, = Ruby's `MAX_TRUSTED_SOURCE_BYTES`); typed `RubyLexError::Budget { which, limit, actual }` (#18814) | `RubyLexer::push`, `tokenize_ruby_for_version` |

A budget breach is a typed `Budget { which, limit }` error. It MUST NOT be a
panic, an abort or a stack overflow.

The register budget exists because the source and token budgets do not bound
it: Python's and Ruby's trusted budgets (1 MiB, 256 Ki tokens) admit a `main`
of well over 65,536 registers, which used to compile and then fail at VM load
(#18419). A frontend whose other budgets can reach the target VM's frame limit
MUST refuse such a function itself (the JavaScript pilot's fixed 16,384-node
budget keeps it at about 36,900 registers, measured with
`console.log(x,x,x);` repeated, and Perl's 16,384-item budget at most one
register per item), and its
`Budget` names the function and the 1-based start of the statement
that went over. Twig, which is not a LANG84 release-path frontend and has no
`FrontendBudgets` value, carries the same budgets as fixed constants since
#18474: 1 MiB of source, 2²⁰ CST items, 65,536 registers and 2¹⁸
instructions per function, 2²⁰ instructions per module and per linked
multi-module program, 2¹⁶ functions per module, 256-byte names and 1 MiB of
generated record/union names, and bounded type-checker diagnostics
(`type_checker_protocol::bounded`: 256 kept, lists of at most 8 names)
(TW00 "Compile-time budgets"); its file
runners, and `lang-aot`'s, read through `bounded-source-file`: regular files
only, never blocking, size checked before reading, at most the budget plus
one byte read. Its register budget is the stricter of twig-vm's and vm-core's
frame limits (both 2¹⁶); twig-ir-compiler depends on neither, so tests in
twig-vm and in twig-ir-compiler (vm-core as a dev-dependency) pin the
number to both. Registers the compiler emits after the last statement (the
`ret 0` epilogue) are reserved while statements are lowered, so the refusal
always points at source, and the check is exact: a function of exactly the
limit compiles and runs. The finished module is then put through the VM's own
load-time check (`VMFrame::check_register_limit`) as a backstop. Every frontend MUST carry hostile-input
probes run in a child process, so that an abort is distinguishable from an
error. The probes cover deep nesting, long flat operator chains, unterminated
constructs, and every new lexer extension's stack or queue.

### C6. Error spans

Every frontend error MUST carry the release ID and a 1-based start line and
column. Lexer errors point at the offending character. Parse errors point at
the furthest failure position and list the expected terminals. `Unsupported`
errors name the CST rule and the node's start and end span. Backend refusals
carry function, op and backend (LANG83 `UnsupportedOps`). End positions SHOULD
be included wherever the CST provides them. `Token` currently records only its
start position. Adding a byte offset and an end position to `Token` is a
follow-up and not a prerequisite for this contract.

Error categories (one `FrontendError` enum per frontend, mapped into
`LangAotError::FrontendError`): `Lex`, `Parse`, `Unsupported`, `Budget`,
`UnknownRelease`, `ReleaseNotAvailable`.

### C7. LANG83 operation validation

1. Every emitted instruction MUST be either a LANG83 registry entry (Op or
   Builtin) whose status is not `Later`, or a pre-registry instruction that
   the registry does not gate. The pre-registry set is shrinking. Since
   LANG83 PR7f-1 a dynamic value (an integer, nil, a symbol, a boolean or a
   pair in one tagged word) is built and taken apart with the registered
   `Dynamic` builtins (`dyn_pair_new`, `dyn_tag`, …), not with unregistered
   `dyn_*` names. Since PR7f-2 a language's truthiness, `not`, equality and
   exit code over those values are module code its compiler emits, never a
   runtime call. What remains is the source-level builtin vocabulary the
   Lisp-family and CAS frontends still emit (`+`, `cons`, `null?`,
   `equal?`, …), which the backend pipelines translate after
   `check_module_for`; LANG83 PR7f-3 moves that translation into the
   frontends, and a new frontend MUST NOT add to it.
2. A new operation a frontend needs is added to the LANG83 registry first, in
   its own PR, with every backend's `op_support` declaration. The frontend PR
   that emits it comes after.
3. The produced module MUST pass `interpreter_ir` module validation. The
   frontend's own tests MUST run `lang_aot::check_module_for` for all nine
   backends on the subset corpus. A `Refused` result is acceptable at stage
   B(S) only as a compile-time refusal (see [Status stages](#status-stages)).
4. Trap kinds come only from `interpreter_ir::exception_kind`, and they are
   neutral: a language's error class is mapped onto the kind that names
   its condition (`NameError` and `ReferenceError` both become
   `Trap.Unbound`). There is no language-namespaced kind: LANG83 PR7d
   retired the `LANGUAGE_TRAP_KINDS` table, and `exception_kind::is_trap_kind`
   (the seven built-in `Trap.*` leaves) is the whole closed set. A
   catchable language exception will be a value the frontend builds once
   AOT00 T2 exceptions land, never a trap kind.
5. Rule 2's "new operation" must be language-neutral (C2 "Language-specific
   IIR"). A frontend that needs a language's formatting, coercion or
   equality asks LANG83 for the neutral primitives underneath it, such as
   `f64_class`/`f64_digits`/`f64_exp10` for float output. It then emits the
   language rule itself.

### C8. CST contract per release

The IIR compiler depends on rule names and child shapes, so each language
keeps those names stable across releases. A rename counts as a breaking change
to the compiler. Each IIR compiler crate MUST carry a `cst_contract` test. For
every release whose `iir_status` is non-empty, the test checks that every
rule name the compiler dispatches on exists in that release's compiled
grammar. Shape assertions run on the subset corpus.

## Versioning

### Every tagged release

The release unit is the **upstream tag**: a git tag in the language's
canonical source repository, or, for languages without one, a dated published
edition or version. A language's inventory MUST list every such release from
the earliest through the newest at the time of the inventory PR, including
maintenance, patch-level, preview, alpha, beta and release-candidate tags.
Tags that upstream itself says are not releases are excluded in a header
comment that gives the reason, as with Perl's `v5.17.7.0`.

### `code/grammars/<dir>/releases.csv` schema

LANG82's Perl inventory (`release,date,perlhist_line,grammar_status`) is the
precedent. LANG84 fixes a common header. Language-specific extra columns MAY
follow the required ones. Leading `#` lines are provenance comments covering
retrieval date, upstream URLs, and blob or commit IDs of the history sources.

| Column | Required | Values |
| --- | --- | --- |
| `release` | yes | Upstream public spelling (`2.7.8`, `1.8.7-p374`, `3.0.0-preview1`, `3.13.0rc2`, `es5.1`, `js1.8.5`, `5.004_04-m1`). Unique. Charset `[A-Za-z0-9._-]`; anything else is normalized by a mapping documented in the directory README. |
| `date` | yes | ISO `YYYY-MM-DD`, or ISO reduced precision `YYYY-MM` / `YYYY` when the source states only a month or year (it sorts as the start of that period). Uncertain dates take a `?` suffix, and the README states the source. |
| `channel` | yes | `final`, `patch`, `preview`, `alpha`, `beta`, `rc`, `dev`, `trial`, `edition` |
| `source_ref` | yes | Tag name plus resolvable URL, or archive URL, or document URL |
| `source_sha` | yes | Git commit or tag object ID, or SHA-256 of the archive or document; `-` only for a row still pending evidence |
| `predecessor` | yes | Release ID this release's syntax derives from: the previous release on the same branch, or the branch point. Empty only for the first release. |
| `grammar_status` | yes | `pending`, `partial`, `complete` (LANG82 meanings) |
| `grammar_stage` | yes | `none`, `G`, `P` (measured; see below) |
| `grammar_subset` | yes | The subset a `partial` pair covers, or `full`, or `-` |
| `iir_status` | yes | `;`-separated subset names at stage I, or `-` |
| `backend_status` | yes | `;`-separated subset names at stage B, or `-` |
| `profile` | yes | `ReleaseProfile` name, or `-` when `iir_status` is `-` |

Row order is **canonical inventory order**: chronological by `date`, with
ties broken by upstream tag-creation order and then lexically. Release IDs are
never ordered or compared as semantic versions. Interleaved maintenance
branches, for example Ruby 1.8.7-p374 (2013-06) released after 2.0.0-p0
(2013-02), make semver order wrong for scheduling and lineage. Syntax lineage
follows `predecessor`, a tree. Inventory order schedules work: earliest first.

A reduced-precision date sorts as the start of its period, but it is not
forced there. A row may sit anywhere its period allows. The order check passes
when some day inside each row's period makes the column non-decreasing. This
keeps perlhist's `5.000alpha4 1993-???-??` between alpha3 (1993-10-10) and
alpha6 (1994-03-18), where upstream lists it. *(Amended in 2b. The 2a check
put every reduced date at the start of its period, which would have moved
alpha4 ahead of alpha1.)*

Migration of the Perl inventory: the existing columns are kept. `perlhist_line`
becomes a language-specific extra column. The schema PR adds the required
columns and fills them mechanically: `partial` rows become `grammar_stage=P`
with `grammar_subset=pl-decimal-print`, and `pending` rows become `none`.
The rules used for the other columns (ISO dates, row order, channel, source,
and lineage) are in `code/grammars/perl/README.md`.

`code/scripts/release_inventory.py check` (new) validates the following:

- the header, uniqueness and charset
- the date order
- that the `predecessor` graph is acyclic and points to earlier rows
- the monotonic claims: B(S) ⇒ I(S) ⇒ `grammar_stage=P`, and `partial` or
  `complete` ⇒ P
- that every non-pending row has both pair files and every pair file has a row
- that every named subset exists in `subsets.csv`, and every named profile in
  the compiler crate

It reads columns by header name and fails on an absent column (lesson: *read
the inventory header before grouping release statuses*).

Pre-LANG84 pairs that are not release pairs, such as Python's minor-line
`python3.12.*`, are declared in a header comment,
`# legacy-minor-line-pairs: python2.7 python3.0 ...`. The pair-file check skips
the stems it lists and fails if a listed stem has no files.

**Status (2a).** The first `check` landed with the phase 2a inventories. It
covers the header, uniqueness and charset, date format and order, the
predecessor rule (an earlier row; empty only on the first row), the allowed
status values, the monotonic claims, pair files in both directions, declared
subsets, and named profiles. ~~`--matrix` is not implemented yet. Perl's
inventory keeps the LANG82 header and is reported as skipped until the
phase 2b migration.~~ *(Superseded by 2b, below.)*

**Status (2b).** Every inventory, Perl's included, now has the common header,
and the legacy-schema skip (`LEGACY_SCHEMA`) is gone. CI runs
`release_inventory.py check --matrix`. grammar-tools' Perl release family
reads `grammar_stage` from its column like Ruby's, so the 4a stopgap that
derived it from `grammar_status` (`StageSource::DerivedFromStatus`) is
removed; every release family requires the column.

- **Perl migration.** All 776 rows keep their IDs and `grammar_status`.
  `perlhist_line` stays as an extra column, and `lineage` is added
  (`first`/`line`/`branch-point`, as for Ruby and Python). The migration
  converted dates to ISO and reordered 164 rows into date order. It derived
  `channel` from the ID. It cited the upstream tag (493 rows) or the pinned
  `perlhist.pod` line, at commit `d97e2dc0ca5f…`, as `source_ref`. It derived
  `predecessor` from per-ID lines rather than git ancestry. 2c is expected to
  confirm that lineage. `iir_status`, `backend_status` and `profile` stay `-`:
  stage I for `pl-int-print` needs the corpus and the `release_subsets` test
  from 4c. The reordering changes only the order of the generated
  `INVENTORY`/`SUPPORTED_RELEASES`. It moves no release to another
  table, changes no `g_` module, and does not change the first release of any
  class. The grammar-tools reader now refuses a row whose field count differs
  from the header's. The perl-parser tests read the CSV by header name, and
  none of them matches `,partial` row endings any more.
- **`subsets.csv`** for `perl/` (`pl-decimal-print`, LANG82; `pl-int-print`,
  LANG81), `ruby/` (`rb-int-puts`, LANG80), `python/` (`py-float-print`,
  LANG79) and `ecmascript/` (`es-number-log`, LANG78). The checker reads the
  four columns by name. It requires a subset name matching
  `[a-z0-9]+(-[a-z0-9]+)*`, other than `full`, and a non-empty description.
  `corpus_dir` must be exactly `corpus/<subset>`, so a cell cannot point
  outside the grammar directory. `spec` must name a file in `code/specs/`, and
  `subsets.csv` must not exist without a `releases.csv`. A subset claimed at
  I or B needs at least one positive corpus case. Every case has exactly one
  source file and exactly one of `.expect` or `.reject`. Every `.expect` has a
  `.cite`, and an `.expect@<profile>` override has a plain `.expect`.
- **`--matrix`** (contract for 4c). For each release R claiming B(S), each
  positive case C of S needs one of three things. `release_classes.csv` can
  mark (C, R) `rejected`, meaning R does not accept C: R's grammar does not
  parse it, or a `.reject@<profile>` override puts it outside R's profile
  (the second reading added in 4c). A
  `lang_matrix` row can run C on R. Or `release_classes.csv` can put (C, R) in
  an IIR-identity class whose representative (its first release in inventory
  order) has such a row. `release_classes.csv` (`subset,case,release,class`,
  where `class` is 12–64 hex digits of the IIR hash, or `rejected`) is
  written by 4c's `release_sweep.rs`. A `lang_matrix` row counts when it names
  `release: Some("<id>")` and `case: Some("<subset>/<name>")`. The `case`
  field is new: it ties a row to a corpus case without comparing program
  text. The checker reads `Prog { .. }` literals with string and character
  literals masked, so program text cannot be mistaken for a field. It fails
  on a row naming an unknown release or case, and on a malformed or
  duplicate class entry. Matrix rows that name no release are counted in a
  note rather than failed until 4c adds the field to the 11 Perl rows.
  *(Since 4c such a row fails the check.)* Each
  inventory prints a coverage line (`N backend claim(s); case coverage …`),
  so a pass with zero claims is visible rather than silent.

### Materialized pair per release

As in LANG82, every non-pending release has its own
`<prefix><release>.tokens` and `<prefix><release>.grammar`. No release is an
alias to another's files. The prefix is the existing file stem: `ruby`,
`python` and `perl` for those languages. The `ecmascript/` directory takes no
prefix, because its IDs already start with `es` or `js`.

**Evidence automation.** `code/scripts/release_evidence.py` (new) records,
per release, the blob IDs of the upstream files that define syntax:

| Language | Upstream syntax files |
| --- | --- |
| Ruby | `parse.y`, `defs/keywords`, and `prism/config.yml` from 3.3 |
| Python | `Grammar/Grammar` or `Grammar/python.gram`, `Grammar/Tokens`, `Parser/tokenizer.c` |
| Perl | `perly.y`, `toke.c`, `keywords.h` |
| JavaScript | the edition document's digest |

A release whose syntax blobs are identical to its predecessor's MAY have its
pair produced mechanically: a copy of the predecessor pair with a header that
cites both releases' identical blob IDs. That counts as LANG82 "release
evidence". A release with changed blobs needs a reviewed delta that records
what changed and which subset is affected.

### Compiled tables deduplicate identical grammars

`grammar-tools generate-rust-compiled-grammars <pkg>` reads the release list
from `releases.csv` (non-pending rows) instead of the hard-coded
`*_VERSIONS` arrays in `programs/rust/grammar-tools/src/lib.rs`. For each pair
it:

1. Parses the pair and serializes it canonically, dropping comments and
   `line_number` fields.
2. Hashes the result with SHA-256.
3. Emits one module per **distinct** hash, named `g_<first 12 hex>`.
4. Emits `token_grammar(release)` and `parser_grammar(release)` match arms
   that map every release ID to its module, plus `SUPPORTED_RELEASES` in
   inventory order.

Grammar line numbers in diagnostics come from the first release in each
class. A regeneration check fails CI if `_grammar.rs` disagrees with the CSV
or the files. If one crate's compiled size or build time becomes a problem,
eras MAY be gated behind cargo features (see [Open questions](#open-questions)).

### Selection API

- CLI: `lang-aot --lang ruby@2.7.8 prog.rb`. A bare `--lang ruby` uses
  `DEFAULT_RELEASE`. `Language::parse` splits on the first `@`.
  `detect_language_from_path` returns a language with no release.
- Library: `lang_aot::compile_source_to_iir_at(language, release: Option<&str>,
  source, module_name) -> Result<IIRModule, LangAotError>`. The existing
  `compile_source_to_iir` becomes `..._at(language, None, ..)`.
- Frontend crates: `<lang>_iir_compiler::compile_source_at(source,
  release: Option<&str>, module_name, &FrontendBudgets)`. The existing
  `compile_source` delegates to it with `None`.
- New `LangAotError` variants: `UnknownRelease`, `ReleaseNotAvailable`.
- Release-named variants such as `Algol60` and `Cobol60` become
  `Algol`/`Cobol` with releases. Their old spellings (`algol60`, `cobol60`)
  remain as aliases that resolve to an **explicit** release (`algol@1960`,
  `cobol@60`), never to a default.

### Release profiles

Some semantics differ between releases while the CST stays the same: Python 2
versus 3 `/` on integers, `print` as a statement, Ruby 1.8 `?a` being an
Integer where 1.9 makes it a String. These differences are carried by
`ReleaseProfile`, a plain struct of semantic switches defined in the IIR
compiler crate (`profiles.rs`), such as `int_div: IntDiv::Floor` or
`char_literal: CharLit::Integer`. Each CSV row names its profile, and many
releases share one. Branching on profile fields is the **only** way the
compiler varies by release beyond the CST shape (C2).

### Status stages

Each stage is measured per (release, subset S) by a named test. The CSV may
claim only what the test proves.

| Stage | Meaning | Proven by |
| --- | --- | --- |
| **G** | Both files exist, `grammar-tools validate` passes for each, the tokens/grammar cross-validator passes, and the header cites `source_ref` and `source_sha` | `grammar-tools validate`/`cross-validate` over every non-pending row |
| **P** | Positive and negative parse probes for the release's declared `grammar_subset` pass through the compiled tables, and hostile probes return errors | `cargo test -p <lang>-parser release_probes` |
| **I(S)** | Every corpus case of subset S that applies to the release compiles to IIR that validates and passes C7. Every negative case is rejected with a typed `Unsupported` or `Parse` error naming the release | `cargo test -p <lang>-iir-compiler release_subsets` |
| **B(S)** | For subset S, every case runs on **all nine** LANG83 backends (x86_64, aarch64, LLVM, WASM, JVM, CLR, BEAM, VM, JIT) with output matching the oracle, **or** the backend refuses the module at compile time with `UnsupportedOps`. A miscompile, a silent skip of an in-process backend, or a runtime refusal fails the stage | `lang_matrix` rows plus the release sweep (below) |

Subsets are declared in `code/grammars/<dir>/subsets.csv`
(`subset,description,corpus_dir,spec`), for example
`rb-int-puts,LANG80 integer puts subset,corpus/rb-int-puts,LANG80`.

### Corpora and oracles

The corpus lives under `code/grammars/<dir>/corpus/<subset>/`. Each case is
`<name>.<ext>` plus `<name>.expect` (stdout, exit code, or
`trap:<kind>` after a stdout prefix, mirroring LANG83 `StdoutThenTrap`) and
`<name>.cite`. A case may carry `<name>.expect@<profile>` overrides. A case
applies to a release when the release lists the subset and its grammar parses
the case. Negative probes live in `<name>.reject`, with the expected error
category. A positive case may also carry `<name>.reject@<profile>`: under that
profile the case is outside the subset and must be refused with the named
category, because the release's own semantics for it are not established
(Perl's negative zero, below). *(Added in 4c.)*

Every `.expect` file MUST have an oracle record in its `.cite`. One of:

- **Host interpreter**, for current releases. The CI image's `ruby`,
  `python3`, `node` or `perl` produced the output. The record gives the exact
  interpreter version, and the case is checked only against that release row
  (and, through IIR identity, its class). Lexing parity MAY use `Ripper.lex`
  or `Prism.lex`, CPython `tokenize`, or Acorn as differential oracles.
- **Pinned historical source**, for older releases. The record names the tag
  plus SHA and the file and line (grammar, tokenizer, a test in the release's
  own suite, test262 with its `features` metadata, ruby/spec, CPython
  `Lib/test`), or a section of the edition document.
- **Optional nightly historical-interpreter containers.** Container images
  pinned by digest that build an old interpreter from its tagged source. They
  run in a network-sandboxed nightly job that is never blocking. Their
  outputs may be committed as oracle records with the image digest.

### CI bounding

There are about 1,200 Ruby, about 680 Python and 776 Perl releases, so every
release cannot run on every backend in every PR. The bound is computed, not
hand-picked:

1. **Compile everything.** For every release claiming I(S), compile every
   applicable case of S to IIR. This is in-process and cheap.
2. **IIR identity classes.** Group the releases by the hash of the produced
   IIR, ignoring the `release` field. Within a class, releases are
   indistinguishable to every backend. The CI asserts each case's class
   membership and fails if a release silently changes class without a CSV or
   profile change.
3. **Boundary releases.** The first release of each class (in inventory
   order), plus the `DEFAULT_RELEASE` and the newest release. Boundary
   releases run on all nine backends: per PR for classes whose grammar,
   profile, compiler or backend changed (per build-tool diff), and nightly for
   all classes.
4. **Every other release** is covered by compile-only plus IIR identity with
   its boundary representative.

`lang_matrix`'s `Prog` gains `release: Option<&'static str>`. It is required
(`Some`) for every language with an inventory, and `None` only for in-repo
languages without one. It also gains `case: Option<&'static str>`
(`"<subset>/<name>"`), which names the corpus case the row runs. *(Added in
2b for `--matrix`.)* A new `release_sweep.rs` test performs steps 1–2 and
generates the boundary set. `release_inventory.py check --matrix` fails if a
release claims B(S) while a case of S has neither a matrix row on its
boundary release nor membership in a class whose representative has one.
Since phase 4c every row of a language with an inventory must name its
release (and the corpus case it runs); a row that names none is an error.
Perl's rows name the three IIR-identity class representatives. Ruby's and
Python's rows name their default releases (3.3.6, 3.13.16) and, since phases
5b and 7b slice 2, each class representative from their own
`release_sweep.rs`.
Corpus overrides `<name>.expect@<x>` and `<name>.reject@<x>` both need the
plain `.expect`; `<x>` is a profile some `profiles.rs` defines (Perl's
`zero_and_negation.reject@perl_nv`) or a row of the language's `releases.csv`
(Python's `int_underscores.reject@3.0a1`).

## grammar-tools capability extensions

Each extension lands in its own PR, Rust first, with an F-series spec (an
F10 amendment or a new F-number assigned at the time). It is backward
compatible: grammars that don't use it behave byte-identically. It has
validator checks and the budgets of C5.

New section names (`pairs`, `goals`, `goal_of`, `line_terminators`,
`deferred`, `max_pair_depth`) join the F04/F10 reserved set, and none of them
can be used as a group name.

The non-Rust grammar-tools ports (Python, Ruby, TypeScript, Go, Elixir) MUST
**reject** a grammar file that uses an extension they do not implement, with a
clear error. Silently ignoring the extension is not allowed. Porting is
optional and outside LANG84's critical path.

The summary below lists the extensions in dependency order:

| # | Extension | Ruby port | JS rewrite | Others | Replaces |
| --- | --- | --- | --- | --- | --- |
| E1 | Line-start / column guards | needed (R1, R5) | minor (hashbang, Annex B `-->`) | Perl POD/`__END__`, COBOL fixed form | optionally `strip_cobol_columns` |
| E2 | Bracket-kind stack, depth-guarded push/pop, nesting delimiters | needed (R2, R3) | needed (templates, `}` kind) | Perl `q{}` nesting | the hard-coded JS template path in `grammar_lexer.rs` (`template_entry_depths`, `template`/`template_div`) |
| E3 | Mode- and depth-conditional skip | needed (R4) | — | Wolfram, Derive | `drop_bracketed_newlines` hooks |
| E4 | Captured terminators (capture, then literal match) | needed (R3, R5) | — | Perl custom delimiters and heredocs | — |
| E5 | Deferred-body queue (heredocs, `<<~` dedent, FIFO) | needed (R5) | — | Perl heredocs | — |
| E6 | Token-adjacency predicates and ASI in `.grammar` | `@space_before` (R6) | needed (ASI, `[no LineTerminator here]`) | Go-like languages | `javascript-parser/src/asi.rs` on the IIR path |
| E7 | Goal-directed lexing (parser→lexer) and binding predicates | needed (R6) | needed (full regex/division) | Perl (later) | JS `tokenize_javascript_division_only`; `ruby-lexer` `ParserOracle` |
| E8 | Refusal transitions and whitespace conditions | needed (R1a fail-closed until R3–R5; R6 command arguments) | — | any language that ports its lexer in slices | — |

### E1. Line-start and column guards

**Motivation.** Ruby `=begin`/`=end` and `__END__`, and Perl POD (`=pod` …
`=cut`) and `__END__`/`__DATA__`, are recognized only at the start of a line.
Heredoc terminators (E5) are whole lines. ECMAScript 2023's hashbang is legal
only at input offset 0. COBOL and FORTRAN fixed form are column-based.

**Syntax** (`.tokens`, a suffix on a definition):

```
EMBDOC      = /=begin\b[\s\S]*?\n=end\b[^\n]*/  @line_start
DATA_TAIL   = /__END__(\r?\n[\s\S]*)?$/          @line_start
HASHBANG    = /#![^\n]*/                          @input_start
SEQ_AREA    = /[^\n]{1,6}/                        @column(1)
INDICATOR   = /[ *\/D-]/                          @column(7)
```

`line_terminators: /\r\n|[\n\r  ]/` is an optional top-level
directive. The default is `/\r\n|\n/`, which matches what the lexer counts as
a line today.

**Semantics.**

- A guarded definition is tried only when its guard holds at the current
  position.
- `@line_start` holds at offset 0 or immediately after a line terminator.
- `@input_start` holds only at offset 0.
- `@column(N)` and `@column(N..M)` compare the 1-based column, counted in
  Unicode scalar values with no tab expansion, against N or the range.
- Guards also apply to transitions (`on X if line_start -> …`) and to `skip:`
  entries.
- A guard never changes the order of definitions. An unguarded earlier
  definition still wins if it matches.

**Security and budget.** Each guard is a constant-time check. The validator
rejects `@column` values above 4,096 and ranges with N > M.

**Status (E1 slice 1, 2026-10-24).** The Rust `grammar-tools` and `lexer`
crates implement `@line_start` and `@input_start`, and the `line_start`
transition condition (see E8). `@column(…)` and the `line_terminators:`
directive are deferred until a consumer needs them (COBOL fixed form); a
grammar that uses either is rejected with "not implemented yet", not
silently ignored.

- **Where a guard may appear.** On any definition: top-level, `group NAME:`,
  `skip:` and `errors:`. The suffix follows the pattern and any `-> ALIAS`:
  `EMBDOC = /=begin…/ -> COMMENT @line_start`. One guard per definition. An
  unknown `@…` suffix is a parse error.
- **What "line start" means** with the default terminators `\r\n | \n`:
  the cursor is at offset 0, or the character just before it is `\n`. That
  is one array read, and it does not depend on which rule consumed the
  preceding text (a token, a skip pattern, the built-in `NEWLINE`, or the
  built-in whitespace rule). A lone `\r` is not a terminator, matching what
  the lexer counts as a line. Leading spaces end the line start: `  =begin`
  is not at line start, as Ruby requires.
- **Data.** `TokenDefinition` gains `guard: TokenGuard` (`None`, `LineStart`,
  `InputStart`; default `None`). The code generator writes
  `guard: Default::default(),` for an unguarded definition, so no import is
  needed, and the fully qualified `grammar_tools::token_grammar::TokenGuard::…`
  path otherwise. Existing committed `_grammar*.rs` files were updated by
  inserting exactly that line after each `alias:` field, not by regenerating
  them, which would have pulled in unrelated source drift (#14202).
- **Ports.** The Python, Ruby, TypeScript, Go and Elixir grammar-tools reject
  a definition with an `@line_start`/`@input_start` suffix.

### E2. Bracket-kind stack, depth-guarded push/pop, nesting delimiters

**Motivation.** Two cases depend on knowing which opener a closer closes:

- The `}` that closes `#{…}` (Ruby) or `${…}` (JS) ends an interpolation only
  at the depth where the interpolation opened. Today JS hard-codes this in
  `GrammarLexer` (`template_entry_depths`, with `template`/`template_div`
  group names baked into the engine). F10 lists the `}` and `{` kinds as
  residual hard cases.
- Ruby `%w[a [b] c]`, `%q(a (b) c)` and Perl `q{a {b} c}` nest their own
  bracket delimiter.

**Syntax.**

```
pairs:
  LPAREN       -> RPAREN
  LBRACKET     -> RBRACKET
  LBRACE       -> RBRACE
  LBRACE_BLOCK -> RBRACE as RBRACE_BLOCK      # closer retyped by top-of-stack kind
  INTERP_BEGIN -> RBRACE as INTERP_END pop    # closing the frame also pops its group

transitions:
  on INTERP_BEGIN -> push code
  on TEMPLATE_HEAD -> push code
```

A nesting-delimiter token form for single-token literals without
interpolation:

```
PCT_W = nested(/%w/, open: bracket)     # body scanned to the matching closer
```

**Semantics.**

- The lexer keeps a **stack of open pair kinds**. It generalizes today's
  per-character `BracketDepths` counters and is keyed by declared token type,
  not by character.
- An opener token pushes its kind.
- A closer token pops the top kind if that kind's declared closer is this
  token type. The closer is then emitted with the retyped name, if one is
  given, and runs the pair's `pop` action, if one is given.
- A closer that does not match the top kind is a lexer error with a span.
  The lexer does not silently recover.
- Guards `@depth(KIND > n)` and `@top(KIND)` are available on definitions,
  skip entries and transitions.
- `nested(prefix, open: bracket)` matches the prefix and reads the next
  character as the opener. It must be one of the declared bracket characters
  `( [ { <`, mapped to its closer. The body runs to the matching closer, with
  same-kind nesting counted and backslash escapes honoured. The whole literal
  is one token.
- Non-bracket delimiters, and literals with interpolation, use E4.
- After E2 lands, the JS template special case in `grammar_lexer.rs` is
  deleted. `es*.tokens` declare the template pairs instead, and the existing
  template tests are the acceptance gate.

**Security and budget.** The stack is capped at 256 frames by default
(`max_pair_depth:` directive, hard maximum 4,096). An overflow is a `Budget`
error. The `nested` scan is linear with an O(1) counter.

### E3. Mode- and depth-conditional skip

**Motivation.** Some newlines are trivia only in certain contexts:

- Ruby: after a binary operator (EXPR_BEG), and inside `[ ]` and hash `{ }`
  but not inside block `{ }`.
- Wolfram and Derive: inside brackets.

F04 skip patterns are global, so today these need Rust hooks.

**Syntax.**

```
skip:
  WS              = /[ \t]+/
  NL_IN_BRACKETS  = /\r?\n/  @depth(LBRACKET > 0) @top(LBRACKET)
  NL_AFTER_OP     = /\r?\n/  @in(beg)
```

**Semantics.** A guarded skip entry is tried, in order with the other skip
entries, only when its guards hold. `@in(MODE)` tests the active F10 mode, and
E2 guards test the pair stack. If no skip entry matches, the newline falls
through to ordinary definitions, such as a `NEWLINE` token. The skip
`enable-skip`/`disable-skip` toggles are unchanged.

**Security and budget.** Constant-time guard checks. No new state.

### E4. Captured terminators (capture, then literal match)

**Motivation.** Some literals end at a delimiter or terminator chosen by the
program:

- Ruby `%q|…|`, `%r!…!`, and `%Q<…#{x}…>` with interpolation
- Perl `q#…#`, `s{…}{…}`, `tr/…/…/`
- heredoc terminators (`<<EOS`)

Rust `regex` has no backreferences (patterns compile as `^(?:pat)`), so
`/(.)[^\1]*\1/` is impossible. LANG84 specifies **capture-then-literal-match**
instead of backreferences.

**Syntax.**

```
PCT_Q_BEGIN = /%Q(?P<open>[^\w\s])/  -> push dstring { close: closer(open), open: open }

group dstring:
  STRING_END     = $close   @frame_nest(0)
  NEST_CLOSE     = $close   -> frame_nest -1 as STRING_CONTENT
  NEST_OPEN      = $open    -> frame_nest +1 as STRING_CONTENT   # only when open != close
  INTERP_BEGIN   = "#{"
  ESCAPE         = /\\[\s\S]/
  STRING_CONTENT = until($close, $open, "#{", "\\")
```

**Semantics.**

- A pattern may contain **named capture groups**. A `push G { slot: expr }`
  action creates a **frame** on the E2 stack carrying named slots, each at
  most 256 bytes.
- A slot expression is one of:
  - a capture name
  - `first_of(a, b, …)`, the first capture that participated in the match
  - `closer(name)`, mapped through `pairs:` for bracket characters and
    otherwise the same character
  - `not(name)`, a flag that is true when the capture did not participate
  - a literal
- `$slot` in a definition is a **literal** match against the top frame's slot
  value. No regex is built from captured text.
- `until(lit, …)` scans forward to the earliest occurrence of any listed
  literal or slot value. It is linear and uses `memchr`-style search, and it
  requires at least one byte.
- `@frame_nest(n)` and `frame_nest ±1` read and update a per-frame counter, so
  bracket delimiters nest.
- `STRING_END` pops the frame.
- A frame still open at end of input is a lexer error at its opening span.

**Security and budget.** Captured text is never compiled as a pattern, so
there is no regex injection and no pathological backtracking. Slot length is
capped at 256 bytes and frame depth by E2. `until` is O(n) per token.

### E5. Deferred-body queue (heredocs)

**Motivation.** A heredoc's body starts on the *next* line while the rest of
the current line keeps lexing. Several heredocs on one line are read FIFO.
`<<~` removes common indentation. Ruby and Perl (`<<~` since 5.26) both need
this, and no regex lexer can express it.

**Syntax.**

```
HEREDOC_BEGIN = /<<(?P<mode>[-~]?)(?:"(?P<dq>[^"\n]+)"|'(?P<sq>[^'\n]+)'|(?P<bare>[A-Za-z_]\w*))/
                -> defer heredoc { term: first_of(dq, sq, bare), mode: mode,
                                   interpolate: not(sq) }
deferred heredoc:
  body_group: hstring          # lexed with E4 slots; interpolation unless single-quoted
  terminator: $term @line_start @allow_indent(mode in "-~")
  dedent: mode == "~"
```

The quoted forms close with a fixed quote character inside the regex. Rust
`regex` disallows duplicate group names, so the alternatives use distinct
names and `first_of` picks the one that matched. No backreference is used.

**Semantics.** This is MRI's model, written down as data. The lexer keeps a
**body cursor**, initially unset.

1. When a `defer` action fires, the lexer sets the body cursor to the start
   of the next line, if it is not already set.
2. It then lexes the body from the cursor in `body_group`. The body ends at
   the first line that, after optional leading whitespace when
   `@allow_indent` holds, literally equals `$term`, followed by a line
   terminator or end of input.
3. It emits the body tokens followed by `HEREDOC_END`, **immediately after**
   `HEREDOC_BEGIN` in the token stream.
4. It advances the cursor past the terminator line and resumes lexing the
   current line where it left off.
5. When the current line's terminator is consumed, lexing jumps to the body
   cursor and clears it.
6. Several `defer`s on one line therefore read their bodies in FIFO order.
   Tokens keep their true source lines and columns.

`dedent` uses MRI's rule: the minimum indentation over the body's non-blank
literal lines, with a tab advancing to the next multiple of 8. That amount is
removed from `STRING_CONTENT` segments that begin a line. Interpolated
segments are not dedented. A token's value changes; its span does not.

A missing terminator is a lexer error at `HEREDOC_BEGIN`.

**Security and budget.** At most 64 pending heredocs per line and 4,096 per
input. Terminator length is limited by the E4 slot cap. Heredocs nested
inside an interpolation inside a heredoc are limited by the E2 frame cap.
Total work is linear: every byte is lexed once.

### E6. Token-adjacency predicates and ASI in `.grammar`

**Motivation.**

- ECMAScript's restricted productions (`return [no LineTerminator here]
  Expression`, postfix `++`/`--`, `throw`, `break`/`continue` labels, `yield`,
  `async [nlth] function`, arrows) and Automatic Semicolon Insertion are
  grammar facts that change by edition.
- Today ASI is a hand-written retry-on-parse-error pass (`asi.rs`, about 338
  non-test lines). It re-parses once per insertion, which is quadratic on
  hostile input, and it depends on parser error internals.
- The existing `!NEWLINE` lookahead works only when newlines are tokens, and
  that makes the whole grammar newline-significant
  (`grammar_references_newline`).
- Ruby needs whitespace-adjacency facts (`foo -1`, `foo [1]`).

**Syntax** (zero-width elements in `.grammar`):

```
return_statement = "return" [ @no_newline_before expression ] statement_end ;
postfix_expr     = lhs_expr [ @no_newline_before ( "++" | "--" ) ] ;
statement_end    = SEMICOLON | @asi(SEMICOLON, RBRACE) ;
for_header       = "for" LPAREN [ init ] SEMICOLON [ test ] SEMICOLON [ update ] RPAREN ;
command_arg      = @space_before !@space_after_next MINUS primary ;
```

**Status.** The predicates are specified in
[F11](F11-grammar-token-adjacency-predicates.md) and implemented in the Rust
`grammar-tools`, `lexer` and `parser` crates. F11 keeps the syntax above and
completes it so that every fact has both polarities: `@space_before`,
`@no_space_before`, `@newline_before`, `@no_newline_before`,
`@space_after_next` and `@no_space_after_next` (`!@p` is equivalent to the
`no_` form). `@asi(T, C…)` followed on 2026-10-25, specified in F11
"Automatic insertion". The details are below. No shipped `.grammar` uses
either yet: JavaScript (phase 6b) and Ruby (R6) adopt them in their own PRs. The non-Rust
ports already reject `@` with an "unexpected character" error; F11 lists the
parity follow-ups.

**Semantics.** These elements read token flags (`TOKEN_PRECEDED_BY_NEWLINE`
already exists). A new `TOKEN_PRECEDED_BY_SPACE` flag is added. The lexer MUST
set the newline flag when skipped trivia contains a line terminator, including
inside a multi-line comment, as ECMAScript requires.

- `@no_newline_before` succeeds iff the next token lacks the newline flag.
- `@space_before` succeeds iff the next token has the space flag.
  `@space_after_next` looks at the token after it.
- `@asi(T, C…)` succeeds without consuming when any of the following holds:
  - the next token has the newline flag
  - the next token's type is one of the closers C
  - the parser is at end of input

  On success it adds a **synthetic leaf token** of type `T` with a new
  `TOKEN_SYNTHETIC` flag (`8`). The token has zero width (`value` is `""`)
  and takes the position of the next token. The CST shape is then the same
  whether or not the semicolon was written. CST spans skip synthetic tokens,
  so a statement ends at its last written token. F11 gives the exact rules:
  `T` and `C` are token names, `T` is not `NEWLINE`/`EOF`, closers do not
  repeat, and a failure records no expectation.

PEG greediness supplies ECMAScript's "offending token" condition: `@asi` is
tried only after the statement's expression has stopped consuming, so
`a \n (b)` still parses as a call, as the specification requires. Places
where ASI must not apply (the `for` header, an empty statement) use a plain
`SEMICOLON`. All predicates read only the next one or two tokens, so they are
packrat-memo-safe.

**Decision: ASI lives in the grammar, not in a hook.** Reasons:

1. Restricted productions and the ES2015 `do-while` ASI change vary by
   edition and belong in the versioned `.grammar`. A hook would need
   per-release Rust code, which C2 forbids.
2. The predicate form is linear, while retry-and-reparse is not (C5).
3. The current hook exceeds the C3 size limit and inspects parser failures,
   which violates C3.1.

`asi.rs` remains for closurec, a non-IIR consumer, until closurec adopts the
grammar construct.

**Security and budget.** Constant-time predicates. Synthetic tokens are capped
at one per input token, `EOF` included. The cap is checked on the finished
tree, and a parse that exceeds it fails with an "automatic insertion budget
exceeded" error.

### E7. Goal-directed lexing (parser→lexer feedback) and binding predicates

**Motivation.**

- **JavaScript lexical goals.** ECMA-262 defines lexical goal symbols
  (`InputElementDiv`, `InputElementRegExp`, `InputElementTemplateTail`, …).
  The syntactic context chooses the goal. F10 flat modes approximate this from
  the previous token, and F10 records the residual failures: `)` after
  `if (…)`, and `{` as block or object at statement start.
- **Ruby's local-variable rule.** Whether `foo /x/`, `foo -1`, `foo [1]` and
  `foo ::C` are a command call with an argument or a binary operation depends
  on whether `foo` is a local variable *at that point*. MRI's lexer asks the
  parser's local table, and the current `ruby-lexer` imitates this with a
  `ParserOracle` trait.

`GrammarParser::new(tokens, grammar)` takes a fully pre-lexed vector, so
neither case can be expressed today.

**Design.** Instead of the lexer calling into the parser, the **parser tells
the lexer which goal to use** for the token it is about to try, and the
**parser decides locality itself** with binding predicates. This is
context-aware scanning, the same idea as tree-sitter's `valid_symbols`, made
declarative.

**Syntax** (`.tokens`):

```
goals:
  div:    default                       # InputElementDiv: the default patterns
  regexp: default + { REGEX } - { SLASH, SLASH_EQUALS }
  template_tail: default + { TEMPLATE_MIDDLE, TEMPLATE_TAIL } - { RBRACE }
goal_of:
  REGEX: regexp
  TEMPLATE_MIDDLE: template_tail
  TEMPLATE_TAIL: template_tail
```

**Syntax** (`.grammar`):

```
method_def   = "def" @scope(hard) fname [ params ] body "end" ;
block        = "do" @scope(soft) [ block_params ] body "end" ;
param        = NAME@declare ;
assignment   = NAME@declare "=" expression ;
command_call = NAME@unbound @space_before REGEX { call_tail } ;
local_ref    = NAME@bound ;
```

**Semantics.**

- *Goal-directed lexing.* `GrammarParser::new_streaming(lexer, grammar)`
  pulls tokens lazily.
  - When the parser tries terminal `T` at a token boundary, the lexer lexes
    there under `goal_of(T)`, or `default` if none is given.
  - Results are cached by (byte offset, goal, lexer-state hash). The token
    sequence becomes a lattice, and packrat memo keys use token-node IDs
    instead of vector indices.
  - Lexer state, meaning the F10 mode, the E2 frames and the E5 cursor, is
    snapshotted at each token boundary, so backtracking only selects another
    cached branch.
  - A grammar with no `goals:` section takes the old eager path, unchanged.
- *Binding predicates.*
  - `@scope(hard)` starts an empty local table and `@scope(soft)` starts a
    table that inherits the enclosing one. The table ends when the rule ends.
  - `NAME@declare` records the token's value in the innermost table,
    effective for tokens **after** it. This is Ruby's `x = x` rule: the name
    is bound before the right-hand side.
  - `NAME@bound` and `NAME@unbound` match a `NAME` only if its value is, or is
    not, bound at that point.
  - Bindings form an append-only log tagged with token position. On
    backtrack, the log is truncated to its length at the backtrack point.
  - Memo entries record the log version at entry and are reused only when it
    matches.
- *The Ruby case.* `foo /x/` with `foo` unbound: the `command_call`
  alternative tries `REGEX`, and the lexer lexes `/x/` under the `regexp`
  goal. With `foo` bound, `NAME@unbound` fails first. The binary-operator
  alternative then tries `SLASH`, and the lexer uses `div`.

**Security and budget.** At most 2 × source bytes + 1,024 lex calls in total
(C5), after which the result is a `Budget` error, so hostile inputs cannot
drive exponential re-lexing. The binding log is capped at the token count.
Scope depth is capped at the parser depth. `goals:` and `goal_of:` targets are
validated (no undefined goals, no terminal in two `goal_of` entries).

**Replaces.** `tokenize_javascript_division_only` and its `REGEX` deletion.
Before E7, the F10 table already shipped in `es2025.tokens` is enough for
LANG78's numeric subset (see phase 6a). Also replaces the `ParserOracle`
trait in `ruby-lexer`.

### E8. Refusal transitions and whitespace conditions

**Motivation.** A lexer ported in slices (Ruby R0–R7) must fail closed on the
constructs a later slice owns. R1a's string tokens showed why: with
`'…'` lexed but regexps, heredocs and `%q(…)` not yet supported,
`x = /'/ ⏎ system("rm") ⏎ y = /'/` lexed as `SLASH STRING SLASH`, and the
`system` call vanished into a string token. Before R1a, the quote was a lexer
error, so the input was refused. A grammar needs a way to say "this token, in
this lexical state, is not supported yet", and the lexical state for Ruby's
`/`, `<<` and `%` depends on whitespace around the token (`puts /re/` is a
regexp, `a / b` is a division).

**Syntax** (in `transitions:`, an F10 amendment):

```
on (SLASH | SLASH_EQUALS | LEFT_SHIFT | PERCENT) in beg -> refuse
on (SLASH | LEFT_SHIFT | PERCENT) in arg if space_before && !space_after -> refuse
on NAME if line_start -> set-mode beg
```

- `-> refuse` is a new action. When the rule fires, the lexer stops with a
  `LexerError` at the token: `token SLASH ("/") is not supported in mode
  'beg' by this grammar (refused at line L, column C)`. `refuse` must be the
  rule's only action; a rule that mixes it with others is a parse error.
- `if COND [&& COND …]` is an optional condition list between the mode guard
  and the arrow. Each `COND` is `space_before`, `space_after` or
  `line_start`, optionally negated with `!`. All must hold for the rule to
  fire; the rule is otherwise skipped and the next rule is tried, exactly like
  a failed `in MODE` guard.

**Semantics** (all constant-time, read at the moment the rule is tested):

| Condition | Holds when |
| --- | --- |
| `space_before` | the token carries F11's `TOKEN_PRECEDED_BY_SPACE`: trivia or a line terminator was consumed since the previous token. For the built-in `NEWLINE`, which carries no gap flags (F11 hands its gap to the next token), the condition reads that pending gap instead, so `a ⏎` with a trailing space has `space_before`; the emitted token's flags are unchanged. |
| `space_after` | the character right after the token is ASCII whitespace (space, tab, `\n`, `\r`, vertical tab, form feed) or the token ends the input. A one-character peek. |
| `line_start` | the token's first character is at a line start in E1's sense. |

`!c` holds exactly when `c` does not. A rule with no `if` behaves exactly as
before this amendment.

**Data.** `TransitionAction` gains `Refuse`. `ModeTransition` gains
`conditions: Vec<TransitionCondition>`, where `TransitionCondition` is one of
`SpaceBefore`, `NoSpaceBefore`, `SpaceAfter`, `NoSpaceAfter`, `LineStart`,
`NotLineStart`. The generator writes `conditions: vec![],` for a rule without
conditions, so existing generated files were updated by inserting that line
after each `in_mode:` field, as for E1's `guard`.

**Security and budget.** A refusal ends lexing, so it cannot loop. Conditions
add a fixed number of reads per rule tested; the rule count stays capped at
`MAX_TRANSITIONS`. Refusing is always safe: it turns a would-be mis-lex into
an error.

**Fail closed, never drop a rule silently** (security review follow-ups).
A rule that cannot take effect is an error, not a no-op:

- `if` is a whitespace-delimited word in the rule head, so `on X⇥if …` (tab)
  splits like `on X if …`, and a bare trailing `on X if -> …` is a parse
  error. A literal `" if "` split would have made the trigger `X if`, which
  never matches.
- An alias containing `@` is a parse error. `->Y@line_start` would otherwise
  be the alias `Y@line_start` with no guard.
- `validate_token_grammar` rejects `refuse` rules and `if` conditions in a
  `mode: indentation` grammar: that tokenizer never applies transitions.
- `validate_token_grammar` rejects a transition trigger that names no token
  the grammar can emit: a definition or alias (top level or in a group), an
  error definition, `KEYWORD` when the grammar has keywords, or the built-ins
  `NEWLINE`, `INDENT`, `DEDENT` and `EOF`.

**Ports.** The non-Rust grammar-tools reject `-> refuse` (as an unknown
action) and an `if` condition list, with a clear error. They find `if` as a
whitespace-delimited word and treat any `@` in an alias as a guard, for the
same fail-closed reason.

## Compliance and migration

Audit at `dac64374d1`, 2026-10-20. GL = `GrammarLexer` over compiled grammar;
GP = `GrammarParser` → `GrammarASTNode`. Line counts are non-test lines unless
noted.

| Frontend | Lexer | Parser | IIR input | Releases today | Verdict | Migration |
| --- | --- | --- | --- | --- | --- | --- |
| ALGOL 60 | GL | GP | CST | unversioned | Compliant | Inventory (1960 report, 1963 revised, 1976 modified); `Algol60` → `Algol` with releases |
| Axiom | GL | GP | CST | unversioned | Compliant, not in lang-aot | Inventory; `Language::Axiom` |
| Brainfuck | GL | GP | CST | unversioned | Compliant | Single-release inventory (1993) |
| FLOW-MATIC | GL | GP | CST | unversioned | Compliant | Inventory (B-0) |
| Macsyma | GL | GP | CST | unversioned | Compliant | Inventory |
| Maxima | re-exports Macsyma | — | CST | none of its own | No grammar of its own | Own `maxima<release>` pairs from Maxima tags before any `Language::Maxima`. Until then `--lang maxima` is an error, not a silent Macsyma alias |
| Maple, Reduce | GL | GP | CST | unversioned | Compliant, not in lang-aot | Inventory; `Language` variants |
| Nib, Oct | GL | GP | CST | unversioned | Compliant (in-repo languages) | Single-row inventory (see open questions) |
| Python | GL (indentation mode) | GP | CST | 11 release pairs (2.2, 2.4, 2.6, 2.7.18, 3.0a1, 3.5.10, 3.6.0, 3.11.17, 3.12.3, 3.13.16, 3.16.0a1) + legacy minor lines 2.7, 3.0, 3.6, 3.8, 3.10, 3.12 + unversioned | **Compliant; release selection real since phase 7a** for `py-int-print` (`compile_source_at`, I and B for all seven Python 3 releases, `Language::Python` on all nine backends; `--lang python@<release>` since 7b slice 1; release sweep since 7b slice 2; 3.5.10 and 3.6.0 since 7c slice 2); Python 2 `py2-int-print` (print statement, classic `/`, and since 7c slice 2 octal, hex, `0o`/`0b` and `L` literals) on 2.2, 2.4, 2.6 and 2.7.18 with B. since 7c slice 3 `py-float-print` (IEEE floats, true `/`, `repr` output) on the six `py3` releases with B; 3.0a1 is profile `py30` (no floats). LANG79's float pilot still uses the legacy `"3.12"` minor line | 7c (rest) |
| Perl | GL | GP | CST | 118 partial versioned pairs, compiled into 5 distinct token and 2 distinct parser tables; `releases.csv` 776 rows | Compliant; `compile_source_at` selects any checked release; `DEFAULT_RELEASE` is the inventory release `5.38.0` and the unversioned pair is off the IIR path (4b); `IIRModule.release` recorded; `Language::Perl` on all nine backends with `--lang perl@<release>` (4a, 4b) | Phase 4c |
| COBOL-60 | GL + `strip_cobol_columns` | GP | CST | unversioned | Compliant (C3 hook) | Inventory (60, 61, 61-ext, 65, 68, 74, 85, 2002, 2014, 2023); `Cobol60` → `Cobol` |
| Dartmouth BASIC | GL + 2 hooks (`lib.rs`: 391 non-test lines incl. docs) | GP | CST | unversioned | Compliant (C3 hooks) | Inventory (editions 1–7) |
| Derive, Wolfram | GL + `drop_bracketed_newlines` | GP | CST | unversioned | Compliant (C3 hook) | Optional E3 replacement; inventories |
| MacroOct, MacroNib | GL + Oct/Nib GP | GP | CST | — | Base parse compliant; directive layer is a preprocessor | See [Preprocessor dialects](#preprocessor-dialects) |
| McCarthy Lisp | GL | GP | CST | unversioned | Compliant since `mccarthy-lisp-iir-compiler` 0.9.0 (was C2 typed lift via `extract_program` → `Vec<LispExpr>`) | Phase 8 CST rewrite done; inventory (LISP 1, 1.5) |
| Twig | GL | GP | CST | unversioned | Compliant since `twig-ir-compiler` 0.46.0 (was C2 typed lift via `ast_extract.rs` + `ast_nodes.rs` → `twig_parser::Program`). The TW05-B gate's checker still lifts internally; see open question 2 | Phase 8 CST rewrite done; single-row inventory (see open question 5) |
| JavaScript | GL with the F10 regex/division table (es2015–es2025; es3/es5 pending) | GP over `es*.grammar` + `asi.rs` (≈338) | CST (`parse_javascript_cst_bounded`) | 14 pairs (es1, es3, es5, es2015–es2025) + unversioned; `releases.csv` 29 rows, es2016–es2025 at stage P, I and B(`es-number-log`); `compile_source_at` selects any claiming edition (default es2020), and `--lang javascript@<edition>` reaches it from `lang-aot` | **Partial:** the IIR compiler walks the CST since `javascript-iir-compiler` 0.3.0 (decision 6 met; was a C2 typed lift via `bridge.rs` (≈4,214) → `javascript_ast::Program`). The runtime `REGEX` deletion is gone since 6a (`javascript-lexer` 0.10.0). Still non-compliant under C2: `asi.rs`, which is longer than a small hook, remains until 6b replaces it | Phases 6a, 6c, 6d and 6e done (6d: es2016–es2025 claim `es-number-log` at stages P and I; 6e: `Language::JavaScript` on all nine backends, B for es2016–es2025); 6b (needs `@asi`) remains; es3/es5 need F10 in Swift grammar-tools before they can claim |
| Ruby | IIR path: GL over `ruby<release>.tokens` (R0 pairs). Legacy non-IIR callers: hand-written `ruby-lexer` (≈2,200 lines) driving `ruby-1.8.lexer.states.toml` (1,917 lines) | GP over `ruby<release>.grammar` (IIR path) or `ruby.grammar` (legacy) | CST | 5 R0 pairs (0.49, 0.50, 3.3.5–3.3.7) + unversioned | **Compliant on the IIR path since phase 5a**: `ruby-iir-compiler` walks the release CST; I(rb-int-puts) for 3.3.5–3.3.7, `Language::Ruby` on all nine backends, `--lang ruby@<release>` since 5b slice 1; release sweep and B for 3.3.5 and 3.3.7 in 5b slice 2. The hand-written lexer remains only for non-IIR consumers | R1–R7 (phase 3) |

### Ruby: port the lexer to `ruby<release>.tokens`

The current lexer is replaced, not wrapped. The port is staged by feature.
Each slice adds tokens to the per-release pairs, earliest release first, and
is checked by differential tests against the current `ruby-lexer` and against
`Ripper.lex`/`Prism.lex` for the host Ruby's release.

| Slice | Constructs | Needs |
| --- | --- | --- |
| R0 | Integers (decimal, `0x`, `0b`, `0o`/leading `0`, `_` separators), floats, identifiers, constants, `@iv`, `@@cv`, `$g`, `:sym`, `?c`, keywords, operators (`**`, `<=>`, `>>`, compound assignments, `&.` from 2.3, `..`/`...`, `->` from 1.9), `#` comments, `\` line continuation, `NEWLINE`/`;`. Newline-after-operator continuation is handled in `.grammar` with optional `NEWLINE` after binary operators | nothing new (F10 exists) |
| R1 | R1a: non-interpolating strings `'…'`, simple `"…"` (parked until after R4/R6). R1b: `=begin`/`=end`, `__END__` (**done** for 3.3.x; 0.49/0.50 had `__END__` from R0) | E1 |
| R2 | Interpolation `"…#{…}…"`, backticks, `:"…"`, char escapes | E2, E4 |
| R3 | `%w %W %i %I %q %Q %r %s %x %()` with nesting brackets and arbitrary delimiters | E2, E4 |
| R4 | Regex literal versus division, and modifier `if`/`unless`/`while`/`until`/`rescue`, via F10 flat modes (EXPR_BEG/END/ARG/FNAME/DOT); newline trivia after operators and inside `[`/hash `{` | F10, E3 |
| R5 | Heredocs `<<ID`, `<<-ID`, `<<~ID`, quoted IDs, several per line | E1, E4, E5 |
| R6 | Disambiguation that depends on locals: `foo /x/`, `foo -1`, `foo [1]`, `foo ::C`, `p *a`, `foo &b` | E6 (`@space_before`), E7 |
| R7 | Per-release lexical deltas along the `predecessor` tree: 1.9 hash labels and `->`; 2.0 `%i`; 2.1 `1r`/`1i`; 2.3 `<<~`, `&.`; 2.6 endless range; 2.7 `_1` and beginless range; 3.0 `=>` rightward assignment and endless `def`; 3.1 `{x:}` and anonymous `&`; 3.2 anonymous `*`/`**`; 3.4 `it` | per-release pairs |

**R0 note: line-start state.** Ruby's lexer returns to EXPR_BEG at every line
start, which R0 pairs express as `on NEWLINE -> set-mode beg` (the `;` token takes
the same rule). Per the F10 amendment of 2026-10-20 the engine's
built-in `NEWLINE` participates in transitions like any declared token. R0
pairs written before that amendment pinned "the previous line's mode carries
over" as a documented divergence; they should adopt the `NEWLINE` rule and
drop the divergence.

R0 is the only slice phase 5 needs. At phase 5 the IIR path stops using
`ruby-lexer`: `ruby-parser` builds `GrammarLexer` over `ruby<release>.tokens`
for the IIR entry points. After R6 reaches parity on the corpus, the state
machine TOML, the action interpreter and `oracle.rs` are deleted, and
`ruby-lexer` becomes the usual thin `GrammarLexer` wrapper.
`ruby-lexer-state-machine.md` and the era list in
`ruby-version-evolution.md` are then marked superseded by LANG84.

**R1 is split, and R1a is parked until after R4 and R6 (2026-10-24).** R1's
comments need E1 line-start guards; its strings need nothing new. So R1 became
R1a (non-interpolating `'…'` and `"…"`) and R1b (`=begin`/`=end` and
`__END__`).

Three security reviews of R1a each found new inputs that make a string token
span code Ruby runs, because R0's flat modes only approximate Ruby's EXPR
states. A quote inside a literal R1a does not lex (regexp, heredoc,
`%`-literal, `?'`) then starts a string that swallows the following lines. E8
refusal rules closed each reported route, and the next review found another.
The order was wrong: a string token is only safe once the lexer classifies
`/`, `<<`, `%` and `?` the way Ruby does, which is R4's job (with R6 for
locals). So R4 comes before R1a, and every input below is part of R4's
regression corpus (each must be refused or lexed exactly as `Ripper.lex`
does):

| Input (valid Ruby unless noted) | What went wrong |
| --- | --- |
| `x = /'/⏎system("rm")⏎y = /'/` | regexp opener lexed as `SLASH` |
| `puts /'/ … puts /'/`, `puts <<A`, `puts %q(')` | command argument |
| `foo.nil /'/`, `foo&.end /'/`, `foo::nil /'/` | keyword as method name |
| `foo.⏎nil /'/` | newline after `.` keeps EXPR_DOT |
| `alias %s(a') %s(b)`, `undef %s(a')` | `%s` symbol in EXPR_FNAME |
| `x ?' + ' : z` (local `x`) | ternary versus character literal |
| `def foo() /'/ end` | `)` of `def` parameters sets EXPR_BEG |
| `a.[] /'/`, `a.[] %(')` | `]` of operator method `[]` is EXPR_ARG |
| `# encoding: shift_jis` then `'Á\'` | a multibyte character ends in `\` (also GBK, Big5, `ruby -Ks`) |
| `{a:b /'/}` (invalid Ruby) | label versus symbol |

Before any string slice lands, magic `coding:` comments naming a non-UTF-8
encoding must be refused, since they change where a string ends. R1b needs
only E1 and goes ahead; its own fail-closed argument is below.

**R1b plan: `=begin`/`=end` and `__END__` (2026-10-25).**

*What Ruby does* (3.3.x `parse.y`, blob `baf391e5`, checked against host
ruby 3.3.6):

- `=begin` is an embedded document only when the `=` is the first byte of a
  line (`was_bol`) and `begin` is followed by end of line, end of input or one
  of ` \t\n\v\f\r\0\x04\x1a` (`word_match_p`). `=beginx`, `  =begin` and
  `x =begin` are ordinary tokens (and syntax errors). The rest of the
  `=begin` line is ignored. Later lines are skipped until a line that starts
  with `=end` under the same word rule; the rest of that line is ignored too.
  With no such line the program is refused ("embedded document meets end of
  file").
- `__END__` ends the program only when it is a whole line: the line, minus a
  trailing `\n` or `\r\n`, is exactly `__END__` (`whole_match_p`), at the
  start of a line. Everything after it is data. `__END__ ` (trailing space),
  `__END__x`, `  __END__` and `__END__\r` at end of input are identifiers.
- A line start is a physical line start: after a `\` line continuation the
  next line starts a line (so `puts 1 + \⏎=begin` is a comment), but inside
  a multi-line literal (regexp, `%`-literal, heredoc body, string) it is not.
- 0.49 and 0.50 have no embedded documents (their `yylex()` has no `=begin`
  path), and `__END__` is a keyword whose token number is 0 wherever the
  identifier appears. Both pairs have lexed it that way since R0
  (`END_OF_PROGRAM` in `skip:`), so R1b changes only the three 3.3.x pairs.

*Tokens* (3.3.5, 3.3.6, 3.3.7; one reviewed body, two copies):

- `skip:` gains `EMBDOC` and `DATA_END`, both `@line_start`. `skip:` patterns
  are tried before every token pattern and before the built-in `NEWLINE`, and
  the regex engine has no lookahead, so each spells Ruby's word rule out with
  an explicit character class and consumes whole lines.
- A top-level `EMBDOC_UNTERMINATED` (`@line_start`, `=begin` plus the word
  rule) is reached only when `EMBDOC` could not find its `=end`, and an E8
  `-> refuse` rule turns it into a lexer error.

*Fail closed.* Skipping lines is only safe where Ruby's lexer is not inside a
multi-line literal at that line start. R0 refuses strings, backticks and
`:"…"` already. The three remaining openers are `/` (regexp), `%`
(`%`-literals) and `<<` (heredocs), and R0 lexes them as operators. R1b does
not try to tell Ruby's literal openers from its operators (that is R4); it
refuses every opener Ruby *might* read as a literal, and proves the rest are
operators in Ruby too:

1. A heredoc needs `<<` immediately followed by `-`/`~`, a quote or an
   identifier character. `HEREDOC_OPEN` matches that shape anywhere and is
   refused, whatever the mode (Ruby reads `x<<y` as a shift when `x` is a
   local; refusing it is the price of not tracking locals).
2. `/`, `/=`, `%`, `%=` with no whitespace after them are refused in every
   mode. That covers `IS_SPCARG` (`foo /x/`, `foo %(x)`) and EXPR_FNAME's
   `%s` (`alias %s(a) %s(b)`) without reading the mode at all.
3. The same four are refused in mode `beg`, where Ruby always opens a literal
   (`x = / x/` and `x = % x ` are a regexp and a string).
4. What is left is an opener followed by whitespace in `default`, `arg` or
   `fname`. Ruby opens a literal there only in EXPR_BEG (`IS_SPCARG` needs a
   non-space next), so the proof obligation is: *wherever Ruby is in
   EXPR_BEG, the pair is in `beg` or refuses*. Ruby enters EXPR_BEG from the
   lexer (operators, `(` `[` `{` `,` `;`, most keywords, newlines) and from
   the parser. The R0 pairs already send every operator, opening bracket and
   non-value keyword to `beg`. Two holes remain, and R1b closes both:
   - **Newlines.** R0's transitions predate the F10 amendment that lets the
     built-in `NEWLINE` fire rules, so a line kept the previous line's mode
     (a documented divergence). R1b adds `on NEWLINE -> set-mode beg`. Ruby
     sometimes keeps the old state across a newline (after `.`, or before a
     leading `.foo`); `beg` is then stricter, never looser.
   - **The parser's own state changes.** `parse.y`'s grammar actions set the
     lexer state in exactly these places: the program start (`beg`), `alias`
     and `undef` operands (EXPR_FNAME), the `def` head (EXPR_FNAME, then
     EXPR_ENDFN after the name), `(expr)` arguments (EXPR_ENDARG), `in`
     patterns (EXPR_BEG; the `in` keyword already gives `beg`), symbols
     (EXPR_END), `class Foo <` (EXPR_BEG; `<` already gives `beg`), string
     interpolation (strings are refused) and, the one that matters, the
     closing `)` of `def` parameters (EXPR_BEG; `f_paren_args`), plus a
     `def (expr).name` singleton. R1b tracks the `def` head with three flat
     modes: `deffname` after `def` (and after `.`/`::` in a singleton name;
     a newline there is ignored, as in Ruby), `defn` after the name (`(`
     opens the parameters), and `defparams` inside them (its `)` gives
     `beg`). Inside the head every opener is refused, and so are nested
     brackets inside the parameters and the `(expr)` singleton, so one `)`
     always closes the list. A test checks that every token kind the pairs
     can emit has a rule in `defparams`, so no token can drop the lexer out
     of it.
5. `__END__` inside an embedded document is part of the document, and
   `=begin` after `__END__` is data, in both Ruby and the pairs.

*Effect on R0 programs.* Programs with heredocs, regexps or `%`-literals were
mis-lexed as operators before and are now refused. So are `x/2`, `a%b` and
`x<<y` without spaces (over-refusal, not mis-lexing). The rb-int-puts corpus,
which always spaces its operators, is unchanged. A line starting with `?a`
or `:sym` after a value now lexes as Ruby does (the NEWLINE divergence is
gone).

*Gates.*
- `ruby-parser`: per-release token tests for the word rule, CRLF, `__END__`
  forms, the refusals and the `defparams` coverage. The Ripper differential
  gains R1b programs: `on_embdoc_beg`/`on_embdoc`/`on_embdoc_end` and
  `on___end__` are trivia.
- `rb-int-puts` gains corpus cases whose output is unchanged by an embedded
  document or `__END__`, plus `.reject` cases for an unterminated `=begin`,
  an indented `=begin` and a heredoc, each with a host-ruby `.cite` record.
- The release sweep and the I/B claims must not change: comments emit no IIR.

**R1b result (2026-10-25).** Landed as planned for 3.3.5, 3.3.6 and 3.3.7
(one reviewed body, two copies by `ruby_release_pairs.py`), with these
details:

- **One positive corpus case.** `rb-int-puts` gained one positive case,
  `embedded_document_and_end`, and two `.reject` cases: `reject_heredoc` and
  `reject_unspaced_slash`, both `Lex`.
  - The planned rejects for an unterminated or indented `=begin` are not
    corpus cases. The corpus rule is that Ruby must accept every `.reject`,
    and Ruby refuses both. `tests/r1b_line_start.rs` covers them instead.
- **Two matrix rows.** The new case runs on 3.3.6 and 3.3.5, all eight
  columns, so Ruby is 30 rows / 240 cells.
- **Release classes.** `release_classes.csv` is regenerated: the class
  digest changes because a case was added, and the partition is still the
  single class {3.3.5, 3.3.6, 3.3.7}.
- **Exploits.** `tests/r1b_line_start.rs` holds six valid-Ruby programs that
  run `exit(1)` behind a document. Host ruby exits 1 on each; all six are
  refused.
  - The heredoc, the `beg`-mode regexp, the `def`-parameter regexp, the
    `%`-literal argument, the `%` statement and `__END__` inside a regexp
    are each pinned.
  - `every_token_kind_has_a_rule_in_defparams` reads each pair and fails if
    any token kind the pair can emit has no rule in `defparams`.
- **Ripper differential.** It gained `23_embdoc` and `24_end_marker`; the
  embdoc and `__END__` events count as trivia.
- **Security review (F1).** A differential fuzz of about 37,000 programs
  against ruby 3.3.6 found no accepted program that runs differently. It did
  find one latent lexer gap. The CHAR classes accepted `?"`, `?'`, `` ?` ``
  and `?#`. Ruby reads `?` as a character literal only outside EXPR_END, and
  our flat modes disagree with Ruby's state in two places:
  - after `.end`, `.self` and the other `set-mode default` keywords used as
    method names after `.` or `::` (Ruby is in EXPR_ARG there);
  - after a local variable (R6).

  So a quote could reach the token stream, or `?#` could become QUESTION
  plus a comment, and a line-start document could then hide code Ruby runs.
  Two programs show it; both fail at parse time today. The four characters
  are now out of every CHAR class, and a new `QUESTION_OPENER` token,
  `/\?["'`#]/`, is refused in every mode. A bare quote or backtick was
  already a lexer error. 0.49 and 0.50 are unaffected: their `?` is always a
  character literal (no ternary token, no state test), so no mode can
  disagree.
  - **F2, the other direction (second review).** Where our mode reads `?`
    as a character literal but Ruby is in EXPR_END (after a local `x`, or
    after a value inside a `def` parameter list), Ruby's ternary `?` is
    followed by a character that itself opens something: `??` (a
    character literal), `?%` (a `%`-literal), `?/` (a regexp) and `?<` (a
    `<<` heredoc). Five programs, all parse-rejected today, made ruby
    3.3.6 print a line our tokens treated as a comment or as data after
    `__END__`. The general rule: **a CHAR spelling whose second character
    opens a string, comment, literal or heredoc under the other reading of
    `?` is refused, in both directions of mode disagreement.** Those four
    are now out of every CHAR class too, and `QUESTION_OPENER` is
    `/\?["'`#?%\/<]/`. The characters CHAR keeps (`! $ & ( ) * + , - . : ;
    = > @ [ ] ^ { | } ~`) open nothing under the ternary reading (checked
    with Ripper on 3.3.6): `:` is a symbol start whose quoted form needs a
    quote (a lexer error), `$`/`@` start a variable, the rest are
    operators or brackets.
  - **R6 note:** keywords used as method names after `.`/`::` still switch
    to `default` (EXPR_END) where Ruby is in EXPR_ARG, and a local `x`
    leaves us in `arg` where Ruby is in EXPR_END. Neither can hide code
    today: strings are unlexed, the regexp, `%` and heredoc openers are
    refused, and `QUESTION_OPENER` refuses every `?` spelling whose two
    readings differ in what they open. But a slice that adds strings,
    symbols or `?:` ternaries must model EXPR_DOT (a `dot` mode entered on
    `DOT`/`SAFE_NAVIGATION`/`COLON_COLON` whose identifiers and keywords
    go to `arg`) and locals (R6), or show in a review why it is not
    needed.

**Status (3.2, R0, 2026-10-20).** Five rows have pairs and claim `partial`,
stage `P`, subset `rb-int-puts`: the start of the inventory (`0.49`, `0.50`,
each reviewed against its tag's `parse.y`) and the current line around
`DEFAULT_RELEASE` (`3.3.5` reviewed; `3.3.6` and `3.3.7` mechanical copies
with identical `parse.y`, `defs/keywords` and `prism/config.yml` blobs). Blob
IDs live in `code/grammars/ruby/pair-evidence.csv`;
`code/scripts/ruby_release_pairs.py` writes the headers and copies and
refuses a copy whose blobs differ. The 3.3.6 token streams of a 22-program
R0 corpus match `Ripper.lex` of ruby 3.3.6 exactly (kind, spelling, line,
column, newlines). Against `ruby-lexer` 17 programs agree and 5 differ, each
a `ruby-lexer` defect the oracle confirms (split `$~`, `?a`, `+4`; `a / b`
read as an unterminated regexp that silently drops the rest of the input).
`0.51` is next: its `yylex()` introduces UPLUS/UMINUS and EXPR_FNAME, so it
needs a reviewed pair, not a copy.

Decisions and deviations in this slice:

- Lex states are F10 flat modes (`beg`, `arg`, `fname`, `default`); no
  grammar-tools extension was needed. Known R0 divergences are listed in each
  `.tokens` header and pinned by tests: `x!=y` without a space (no regex
  lookahead), operator/variable symbols (`:@iv`), `1if`, the space-sensitive
  `foo +1`, and F10 transitions not firing on the engine's built-in NEWLINE
  token (a line starting with `?a`/`:sym` keeps the previous line's mode).
- The `.grammar` files keep `ruby.grammar`'s rule names (C8) and accept
  NEWLINE exactly where the release's lexer would be in EXPR_BEG. The 3.3
  grammar over-accepts `puts (1, 2)` (needs E6 `@space_before`).
- The deduplicating generator lives in the grammar-tools program behind an
  explicit opt-in table (Ruby only); the release list comes from
  `releases.csv`. Parser tables also embed the inventory so `UnknownRelease`
  and `ReleaseNotAvailable` are told apart without reading the CSV at run time.
- `ruby-parser` exposes `parse_ruby_at`/`tokenize_ruby_at` with
  `FrontendBudgets` and `RubyFrontendError`; `DEFAULT_RELEASE` is `3.3.6`,
  provisional until phase 5 gives that row an `iir_status` (C4.4).
- `ruby-iir-compiler` stays on `ruby-lexer`: LANG80 accepts `puts -7 / 2`,
  whose unary reading depends on the space before `-`, so moving it now would
  regress LANG80. Phase 5 moves it together with E6. (Phase 5a moved it
  without E6 and refuses that one form instead; see below.)
- The `corpus/rb-int-puts` directory named in `subsets.csv` arrives with
  stage I in phase 5.

**Status (5a, 2026-10-20).** The IIR path no longer uses `ruby-lexer`.
`ruby-iir-compiler` compiles `rb-int-puts` from the tree `parse_ruby_at`
builds (GL over `ruby<release>.tokens`, GP over `ruby<release>.grammar`), and
`Language::Ruby` runs it on every backend:

- `compile_source_at(source, release, module_name, &FrontendBudgets)` resolves
  an exact inventory ID (`None` is `DEFAULT_RELEASE`, `3.3.6`), looks up the
  release's `ReleaseProfile` in `profiles.rs`, parses with that release's
  pair, and walks the CST in place: borrowed nodes, flat `sum`/`term` chains
  folded left in a loop, no owned AST. `compile_cst` takes a caller-supplied
  tree after measuring it (items, depth, text). Errors are the six C6
  categories, each naming the release and a 1-based position; `Unsupported`
  names the CST rule and span.
- LANG83 ops only: `/` → `i64_div_floor`, `%` → `i64_mod_floor`, `puts` →
  `print_i64` per argument (all arguments are evaluated first, as in Ruby),
  `puts()` → `putchar 10`, end of program → `ret 0`. The `rb_*` builtins are
  gone. Every value is range-checked against `i64` at compile time in `i128`
  (Ruby would switch to a Bignum); a zero divisor is not refused but traps at
  run time with `Trap.DivZero` after the earlier output, matching Ruby's
  `ZeroDivisionError`.
- Stage I is `cargo test -p ruby-iir-compiler --test release_subsets`: the
  new corpus `code/grammars/ruby/corpus/rb-int-puts` (14 accepted cases, 4 of
  them trapping, and 9 `.reject` cases, each with a `.cite` oracle record
  from host ruby 3.3.6) on every release whose `iir_status` claims the
  subset. `releases.csv` now claims `iir_status` `rb-int-puts` and profile
  `ruby33` for 3.3.5, 3.3.6 and 3.3.7, and `backend_status` `rb-int-puts` for
  3.3.6, the release the matrix rows compile (C4.4 is met: the default claims
  an IIR subset). The same test proves 3.3.5–3.3.7 emit identical IIR for
  every case and that the CSV's `profile` column matches `profiles.rs`.
- C8 is `tests/cst_contract.rs` (every dispatched rule and token exists in
  each claiming release); C5 hostile probes run in a child process
  (`tests/hostile.rs`); `tests/iir_path.rs` fails if the crate calls a legacy
  `ruby-lexer` entry point.
- Security review: `i64::MIN % -1` (Ruby: 0) is the one modulus a machine
  `rem` faults on (x86 SIGFPE, LLVM UB, a CLR exception, a Rust panic).
  LANG83 defines it as 0 and the PR1b backends guard it, but the compiler
  folds that edge to `const 0` anyway, so no backend sees it; a corpus case
  and matrix row pin it.
- lang-aot: `Language::Ruby` (`ruby`/`rb`, `.rb`) on the default release.
  Thirteen `lang_matrix` rows, each a verbatim corpus case, declare all eight
  executable columns, and `check_module_for` passes on all nine backends. The
  matrix gained `Expect::StdoutThenTrap` (LANG83's port item): four rows check
  the stdout before the trap and the kind on every column. CLR, BEAM and
  AArch64 execute in CI only; the authoring host had no `dotnet` or `erl`.

Decisions and deviations in this slice:

- **`%` joins `rb-int-puts`.** Each pair's `term` accepts `PERCENT`, cited to
  the tag's `parse.y` (`%left '*' '/' '%'`), and `subsets.csv` says so. The
  3.3.6/3.3.7 copies were regenerated by `ruby_release_pairs.py`.
- **0.49 and 0.50 get no profile.** They parse the subset (stage P), but
  `puts` is only `IO#puts` there (`io.c` line 1196 at `v0_49`), so a bare
  `puts(1)` raises NameError, and `Fixnum#/` truncates (`numeric.c`
  `Ffix_div`). Compiling them is a typed `ReleaseNotAvailable` ("no IIR
  profile"), not 3.3 semantics under a 1994 label. `IntDiv::Truncate` is
  recorded in the profile struct for the first early release that gets a
  profile; the compiler refuses it until LANG83's `i64_div_trunc` leaves
  `Later`.
- **No E6.** `puts -7` (a bare command whose argument starts with `-`) stays
  a parse error, as the R0 grammar already had it; `puts(-7)` and `puts 1 -
  7` work. This narrows LANG80's accepted set by that one form. E6
  (`@space_before`) is not needed for the rest of the subset, so this slice
  does not depend on it.
- **`main` returns `i64` 0**, not `ret_void`. That is the exit status every
  AOT entry point reads, and it avoids the void-entry hazards a void `main`
  hits on the CLR (an empty stack in the `int32` launcher entry) and BEAM
  (`ret_void` returns whatever is in `x0`).
- **Not in 5a:** `IIRModule.release`, `compile_source_to_iir_at`, `--lang
  ruby@<release>` and the lang-aot `UnknownRelease`/`ReleaseNotAvailable`
  variants. They are the lang-aot release API that Perl's phase 4b also
  needs; building it twice would conflict. Phase 4b landed that API with
  Perl as its only inventory language, and phase 5b slice 1 (below) adds
  Ruby to it.

**Phase 5b, slice 1 (release selection).** Ruby joins the lang-aot
release API above (Python's phase 7b slice 1 is the same change for
Python):

- `ruby-iir-compiler` records the resolved ID in `IIRModule.release`, from
  `compile_source_at` and `compile_cst` alike, so a module says which
  release's grammar produced it.
- `Language::has_release_inventory` lists Ruby, so `--lang ruby@3.3.7` and
  `compile_source_to_iir_at(Ruby, Some("3.3.7"), …)` compile against exactly
  that release, and `--lang ruby` against `DEFAULT_RELEASE` (`3.3.6`).
- The frontend's typed errors map one for one: an ID that is not a row is
  `UnknownRelease` with its up-to-five suggestions; a row that cannot compile
  the subset is `ReleaseNotAvailable`, whether it has no grammar pair
  (`3.3.4`, `grammar_stage none`) or a pair but no IIR profile (`0.49`,
  `0.50`: their `rb-int-puts` programs do not run as Ruby 3.3's do).
  `ReleaseNotAvailable` carries a self-describing reason (`no grammar pair:
  …` or `no IIR profile: …`), and lang-aot prints it as `release X cannot
  compile yet (reason)` for every language, because "has no grammar pair"
  is wrong for a Ruby row that has one.

Nothing falls back: `ruby@3.3` is `UnknownRelease`, not 3.3.6.

**Phase 5b, slice 2 (release sweep).** Ruby gets Perl phase 4c's
[CI bounding](#ci-bounding) machinery for `rb-int-puts`, and with it B for
every release that claims I:

- **Sweep.** `ruby-iir-compiler/tests/release_sweep.rs` compiles every
  positive case under every release whose `iir_status` claims the subset
  (3.3.5, 3.3.6, 3.3.7, in `releases.csv` order). It digests each module's
  `interpreter_ir::serialise` bytes with SHA-256 and names each release's
  class by the first 16 hex digits of the digest of its whole outcome
  vector, as Perl's sweep does. It then compares the result with the
  committed `code/grammars/ruby/release_classes.csv`
  (`subset,case,release,class`). `RUBY_RELEASE_SWEEP_WRITE=1` rewrites the
  file; the run that writes fails on purpose and refuses `CI` and
  `GITHUB_ACTIONS`. Only claiming releases are swept: 0.49 and 0.50 have
  pairs but no profile, so they refuse every case. Ruby's corpus has no
  per-release override, so a claiming release that refuses a positive case
  fails the sweep. That is never a `rejected` cell. The test pins the
  representatives, so a new class is a reviewed change.
  `release_subsets.rs` keeps its Debug-based identity check, and both tests
  read the corpus through a shared `tests/common/mod.rs`.
- **Matrix.** The fourteen default-release rows (3.3.6) stay. The matrix
  also runs every case on each class representative, which is the class's
  first release in inventory order. If the three releases form one class,
  that is 3.3.5, not the default. The new rows include the corpus source
  with `include_str!`, as Perl's do. A new named test,
  `ruby_rows_run_their_corpus_case`, mirrors
  `perl_rows_run_their_corpus_case`. Each row names a release and a case,
  and runs exactly that case's source and `.expect`. The rows must equal the
  boundary set read from `release_classes.csv` exactly. The LANG83 check runs
  each row's module compiled at the row's release.
- **CSV.** `backend_status` gains `rb-int-puts` for 3.3.5 and 3.3.7 once
  `release_inventory.py check --matrix` shows that every case is covered,
  either directly or through the class representative.

**Phases 5b and 7b slice 2 result (2026-10-22).** Every release that claims
I(`rb-int-puts`) or I(`py-int-print`) now claims B. `check --matrix` and a
named test prove each claim.

- **Ruby sweep.** One class, `728c8484ef39b2e5`, holds 3.3.5, 3.3.6 and
  3.3.7. Its representative is 3.3.5. `release_classes.csv` has 42 rows
  (14 positive cases × 3 releases) and no `rejected` cell.
- **Python sweep.** Two classes, which differ only in the cases they
  accept. Every release that accepts a case lowers it to the same IIR
  digest. `release_classes.csv` has 90 rows (18 × 5), and one is `rejected`.

  | Representative | Members | Not accepted |
  | --- | --- | --- |
  | `3.0a1` | 1 (`e6a72b170747738e`) | `int_underscores` |
  | `3.12.3` | 4: 3.12.3, 3.13.16, 3.11.17, 3.16.0a1 (`5afb074f1e9583ba`) | — |
- **Matrix.** There are 14 new Ruby rows on 3.3.5, so Ruby has 28 rows and
  224 cells. There are 35 new Python rows, 17 on 3.0a1 and 18 on 3.12.3,
  so Python has 53 rows and 424 cells. All rows use all eight columns.
  `check --matrix` reports 3 Ruby claims: 28 cells direct and 14 by IIR
  class. It reports 5 Python claims: 53 direct, 36 by IIR class and 1 not
  applicable. Dropping one representative row fails the check for every
  release in that class. The authoring host had no `dotnet` or `erl`, so
  CLR and BEAM ran only in CI. Locally, Ruby ran 168 cells and Python 318,
  and the host ruby 3.3.6 and CPython 3.13.16 oracles agree with every row.

Divergences from this spec in 5b/7b slice 2:

- **The default keeps its own rows.** The default release is in the
  representative's class in both languages, but it is not the
  representative. CI bounding step 3 lists the default as a boundary
  release, so its rows stay: 14 Ruby rows on 3.3.6 and 18 Python rows on
  3.13.16. Identical IIR makes those cells redundant with the
  representative's. Perl avoids this only because its default, 5.38.0,
  is a representative.
- **Only claiming releases are swept.** Perl sweeps every checked release,
  because every checked release claims I. The Ruby and Python sweeps take
  the releases whose `iir_status` claims the subset. Ruby's 0.49 and 0.50
  have pairs but no profile, so they have no IIR to class.
- **No newest-release rows.** 3.3.7 and 3.16.0a1 get no rows of their own.
  Their class representative's rows stand for them, as 5.45.3's do in Perl.
- **One oracle for every row.** The host ruby and CPython oracles check
  each row's expectation regardless of the row's release. The
  representatives' rows carry the default rows' expectations, so the 3.0a1
  and 3.12.3 rows are re-checked on CPython 3.13. Per-release host oracles
  stay in `python-iir-compiler`'s `release_subsets.rs`, for 3.11.17,
  3.12.3 and 3.13.16.
- **CI triggering** is the same as in 4c. A change confined to
  `code/grammars/ruby/` or `code/grammars/python/` runs `check --matrix`,
  but not the frontends' `release_sweep`.

### JavaScript: rewrite to walk the CST

1. **6a.** Copy the F10 regex/division table (`start_mode`, `group div`,
   `transitions`) from `es2025.tokens` into every `es*.tokens` that lacks it.
   Delete `tokenize_javascript_division_only` and
   `parse_javascript_program_division_only` from the IIR path. The numeric
   subset's `console.log(-0, 1 / 0, 0 / 0)` lexes correctly under the table,
   because `NUMBER` sets `div` mode. The existing division-chain, regex and
   hostile-spine probes are the gate.

   **6a result (2026-10-24).** Landed for es2015–es2024, with three
   divergences from the plan above:
   - *es1, es3 and es5 have no table.* es1 has no `REGEX` rule, so its `/`
     is always division and it needs none. es3 and es5 are deferred: their
     `.tokens` are also embedded in the Swift and Haskell
     `ecmascript-es{3,5}-lexer` packages, which cannot be regenerated without
     those toolchains, so changing the source now would leave them silently
     stale. 6d must add the table to es3/es5, regenerating those packages,
     before it lets a release select them on the IIR path.
   - *Per-edition tables.* Each table is es2025's, restricted to the token
     names (including `-> ALIAS` targets such as `NUMBER` and `STRING`) and
     keywords the edition defines, so es2015 has no `OPTIONAL_CHAIN` or
     `STAR_STAR`. `template_div` copies the edition's own `group template`
     patterns.
   - *`BIGINT` is a value.* es2025's value list had `NUMBER` but not `BIGINT`,
     so `10n / 2n` lexed `/ 2n…` as a regex attempt. It is added to es2025 and
     every edition with bigints. test262 gains
     `language/expressions/division/bigint-arithmetic.js` (sloppy and
     strict): 69,209 pass, 0 regressions.

   `tokenize_javascript_division_only` (`javascript-lexer` 0.10.0) and both
   division-only parser entries (`javascript-parser` 0.65.0) are deleted.
   The IIR path parses with the new `parse_javascript_cst_bounded`: the
   ordinary moded lexer, the `**` rejection, ASI and the 512 spine bound.
   Compiled grammars were regenerated with the repository tools: the Rust
   lexer `_grammar.rs` (the parser's `_grammar.rs` is untouched, because no
   `.grammar` changed) and the Ruby lane. The Perl, TypeScript and Lua
   embedded copies were already out of date with their `.tokens` sources
   before this phase, and no check pins them, so they were left alone.
   Python, Go and Elixir read the `.tokens` at run time; their JavaScript
   lexer and parser suites pass. (Elixir is not available in the authoring
   container. Its lexer implements F10 and already loads es2025's table.)

   Gate: `javascript-iir-compiler`'s old and new `compile_source` were diffed
   over 18,775 inputs:
   - the sources: 996 repository `.js` files, 11,651 Rust string literals
     from the JavaScript, closure and lang-aot crates, and 6,128 generated
     `/`-heavy edge cases;
   - 18,039 matched exactly (2,673 compiled, 15,366 identical errors);
   - no module differed, no input switched between compiling and failing,
     and nothing panicked;
   - the other 737 are rejected by both sides with different text. 52 are
     the reworded spine and exponent messages. The rest contain a `/…/` that
     used to split into three tokens, and now lexes as one `REGEX` that
     fails later.

   Other suites: `cst_walk.rs` (13), and every JavaScript lexer/parser
   dependent in the Rust workspace (856 tests, 0 failed). closurec: 1,115
   tests. `compile_ast` now agrees with `compile_source` on the regex-aware
   `parse_javascript_typed` CST for sources with slashes, too.
2. **6b.** E6: add `@asi`/`@no_newline_before` to the `es*.grammar` files, and
   stop using `asi.rs` on the IIR path.
3. **6c.** Rewrite `javascript-iir-compiler` (636 lines) to walk the
   `es<edition>` CST. Gate: it must emit IIR identical to the current
   typed-AST pipeline across the whole existing test corpus, then delete the
   `bridge.rs` dependency from the IIR crate. `bridge.rs` stays for closurec.
   **Done** in `javascript-iir-compiler` 0.3.0, ahead of 6a/6b (the
   division-only token goal and `asi.rs` are kept as hooks for now).
   `javascript-parser` 0.63.0 adds `parse_javascript_cst_division_only`, the
   typed division-only entry minus the bridge; the compiler's public
   `compile_ast` takes that `GrammarASTNode`. Borrowed `Copy` handles read
   the precedence ladder, flat binary chains (left fold by index) and flat
   suffix chains in place, with no owned tree; a `check_cst` pass keeps the
   bridge's errors for the compiled subset verbatim and in the same
   whole-program precedence. The IIR crate now names neither `bridge.rs` nor
   `javascript_ast` (source-checked in its tests; `javascript-ast` is a
   dev-dependency, used as a number-decoding oracle). Gate result: old and
   new compilers diffed byte for byte (`Debug` dump of the `IIRModule`, or the
   error text) over every string literal in the JavaScript, closure and jsdoc
   crates' Rust sources, every repository `.js` file under 70 KB, and a
   generated and hand-written edge corpus (8,346 inputs). 8,304 matched
   exactly (2,181 compiled, 6,123 identical errors); no input changed between
   compiling and failing, and no module differed. The 42 others are error
   texts for programs holding a construct outside the subset (both sides
   reject, with no output), two of which made the bridge panic (a string
   token whose unquoted text is a lone quote) and now return an error. Other editions
   plug into the same views: they share the rule names, es5's flat
   `arguments` is read like `argument_list`, and an unknown rule classifies
   as unsupported.
4. **6d.** Add the `ecmascript/releases.csv` rows and make `EsVersion`
   selection real (`compile_source_at`). Remove the hard-coded `Es2020`.

   **6d plan (2026-10-24).**
   - *Releases.* The ECMAScript inventory names one row per published
     edition (`es1` … `es2026`) plus the Netscape/Mozilla `js1.x` versions.
     A release ID is the row's `release` cell exactly; it is also the
     `EsVersion::as_str()` spelling of the edition whose pair it selects
     (`es2017` → `es2017.tokens`/`es2017.grammar`). `js1.x`, `es2`, `es5.1`
     and `es2026` have no pair and stay `grammar_stage none`.
   - *Claiming rows.* `es2015` … `es2025` claim `es-number-log`: grammar
     status `partial`, stage `P`, `iir_status` `es-number-log`, profile
     `ecmascript`. These eleven editions have the F10 regex/division table
     (phase 6a), so the subset's `8 / 2 / 2` lexes as division in each.
     `backend_status` stays `-`: the nine backends are phase 6e.
   - *Not selectable yet.* `es1`, `es3` and `es5` keep `grammar_stage none`.
     es1 needs no table (it has no regex literal), but its grammar lacks
     `let`/`const` and the subset's corpus is written against them; es3
     and es5 still lack the F10 table (6a's divergence). Their `.tokens` are
     embedded in the Swift `ecmascript-es{3,5}-lexer` packages, which
     `swift/grammar-tools/regen-embedded-grammars.sh --check` pins in CI,
     and Swift `grammar-tools` has no `start_mode`/`transitions` support, so
     the table cannot be added without first porting F10 to Swift. A
     request for any of these rows is `ReleaseNotAvailable`, never a
     fallback to a neighbouring edition (C4).
   - *Default.* `DEFAULT_RELEASE` is `es2020`, the edition the IIR path has
     always parsed, so `compile_source` keeps its exact behaviour. It is an
     inventory ID that claims `es-number-log` (C4.4).
   - *Profile.* One profile, `ecmascript`: the subset has no edition-varying
     semantics (Numbers are IEEE doubles and `console.log` formats them the
     same way in every edition). Editions differ only in what they *lex*:
     numeric separators (`1_000`) are ES2021, so that case carries
     `.reject@<release>` overrides for es2015–es2020 and the sweep finds
     two IIR-identity classes.
   - *API* (`javascript-iir-compiler`): `compile_source_at(source,
     Option<&str>, module_name)` returning a typed `FrontendError`
     (`UnknownRelease`, `ReleaseNotAvailable`, `Budget`, `Lex`, `Parse`,
     `Unsupported`); `run_source_at`; `supported_releases()`;
     `DEFAULT_RELEASE`; `SUBSET`. The module records `IIRModule.release`.
     `compile_source`/`run_source` keep their `String` errors and messages
     and select `DEFAULT_RELEASE` through the same path.
   - *Proof.* `javascript-parser` `release_probes` (stage P: positive,
     negative and hostile probes through each claiming edition's compiled
     tables), `javascript-iir-compiler` `release_subsets` (stage I: every
     corpus case under every claiming release, outcomes checked against
     host `node` where it is installed) and `release_sweep`
     (`release_classes.csv`).

   **6d result (2026-10-24).** Landed as planned, with two divergences:
   - *es2016–es2025 claim, not es2015–es2025.* Stage G needs each pair's
     header to cite its row's `source_ref` and `source_sha`. The es2016+
     rows cite a tc39/ecma262 tag commit; es2015's evidence is the Ecma PDF
     whose SHA-256 is still `-` (the archive was unreachable from the
     authoring environment again), so it stays `grammar_stage none` and is
     `ReleaseNotAvailable` until its evidence is recorded.
   - *Header lines moved line numbers.* Adding the three citation lines
     (`source_ref`, `source_sha`, `PARTIAL`) to the twenty es2016–es2025
     pair files shifts every `line_number` in the compiled tables. The Rust
     lexer and parser `_grammar.rs` and the Ruby lane were regenerated with
     the repository tools; only `line_number` fields change. The 65k-line
     "generator drift" 6a reported for the parser `_grammar.rs` is only
     formatting: the committed file is the generator's output run through
     `rustfmt`, and regenerating then formatting reproduces it exactly.

   Results: `javascript-parser` `release_probes` (stage G headers, positive,
   negative, hostile and division-chain probes on all ten editions);
   `javascript-iir-compiler` `release_subsets` (18 corpus cases × 10
   editions, every `.expect` re-checked against host `node` v22) and
   `release_sweep` (two classes: es2016 for es2016–es2020, es2021 for
   es2021–es2025). The default stays es2020, so `compile_source` returns the
   same modules and messages, now with `release: Some("es2020")`. es3/es5
   still lack the F10 table: Swift `grammar-tools` cannot express
   `start_mode`/`transitions`, and its embedded es3/es5 grammars are pinned
   by `regen-embedded-grammars.sh --check`, so that work needs F10 in Swift
   first.

   **6d review fixes (2026-10-24).** Claiming es2021–es2025 put their number
   patterns on the compile path for the first time, and the security review
   found they were wrong in both directions:
   - *Invalid separators were given values.* `[0-9]([0-9_]*[0-9])?` accepted
     `1__0` (printed 10), `0_17` (15, as legacy octal) and `0_8` (8). The
     es2021+ patterns now follow ECMA-262's NumericLiteralSeparator grammar:
     one `_` between two digits; none after a lone leading `0`, none in a
     legacy octal (`017`) or NonOctalDecimal (`08`); none beside `.`, the
     exponent marker or a radix prefix. A legacy octal takes no fraction or
     exponent (`017.5` and `017e1` are SyntaxErrors in node), while the
     NonOctalDecimal forms `08.5` and `08e1` stay valid.
   - *Valid literals were refused.* `FLOAT_NUMBER` required a digit after the
     `.`, so `5.`, `5.e1` and `1.e3` were refused (the last as a member
     access). The fraction digits are now optional, as in es2020.
   - *Defence in depth.* The compiler reports any numeric spelling with a
     misplaced `_`, or a legacy octal with a fraction or exponent, as
     `SyntaxError: Invalid numeric literal` (category Parse), whatever the
     edition. es2016–es2020's patterns still lex `017.5` as one NUMBER (other
     consumers keep that leniency), and the compiler refuses it.
   - *Error categories follow producer text only.* They were found by
     substring, so `console.log(1 "spine limit")` came back as Budget. Each
     test now anchors on a fixed message or prefix, and the depth phrase is
     only honoured inside the parser's expected-list, before `, got`.
   - *Release echoes are bounded after escaping*, so 100 ESC bytes no longer
     echo as 416 bytes.

   The corpus gains 2 positive cases (`trailing_dot_and_legacy`,
   `numeric_separators_radix`) and 10 rejects, every one checked against
   node v22.
5. **6e.** Add `Language::JavaScript` to lang-aot, with matrix rows. JS numbers
   are `f64`, so B(S) for a printing subset depends on LANG83's `f64`
   formatting ops (`f64_to_str_js` / `write_f64_js`, LANG83 PR6). Until then,
   subsets are limited to what LANG83 has registered.

   **6e plan (2026-10-24): blocked on a LANG83 slice, recorded here.**
   `write_f64_js` (PR6a) landed, but it is not enough for B(`es-number-log`).
   Two of the subset's twelve accepted cases need behaviour no registered op
   gives on every backend:

   | Case | Output (node v22) | Blocker |
   | --- | --- | --- |
   | `negative_zero`: `console.log(-0, 0 * -1, 5 - 5)` | `-0 -0 0` | `console.log` formats with `util.inspect`, which keeps the sign of zero. `write_f64_js` is `String(x)`, which prints `-0` as `0`. Telling `-0` from `0` needs the sign bit, and the usual `1 / x < 0` test divides by zero |
   | `infinities_and_nan`: `console.log(1 / 0, -1 / 0, 0 / 0)` | `Infinity -Infinity NaN` | BEAM has no non-finite float: `erlang:'/'/2`, `'*'/2` and `'+'/2` raise `badarith` before one exists (`iir-to-beam` notes this beside its PR6a writer). The registry's `div` is also `DIV_ZERO_ONLY`, with edges that differ by backend (LANG83 "Legacy edge behaviour") |

   B(S) allows a backend to refuse a module at compile time with
   `UnsupportedOps`, but not at run time. A JavaScript module that emits the
   classic `add`/`sub`/`mul`/`div` therefore fails B on BEAM as soon as any
   case overflows to infinity or divides by zero, and `1e308 * 10` makes this
   reachable for every arithmetic operator, not only `/`.

   **Prerequisite (a LANG83 slice, "PR6c"):**
   - **IEEE-754 binary64 ops with defined edges.** Type-first, like
     `i64_*_ovf`: `f64_add`, `f64_sub`, `f64_mul`, `f64_div` and `f64_neg`.
     Each returns the IEEE result, `±Infinity` or `NaN` included, and never
     traps.
     - Every backend whose floats are IEEE lowers them to its native float
       op: LLVM `fadd` and friends, WASM `f64.*`, JVM `d*`, CLR `add`/`div`
       on `float64`, x86-64 SSE2, AArch64 `fadd`, and vm-core and the JIT
       on `f64`.
     - BEAM declares them `Refused` until it has a non-finite
       representation, so BEAM rejects a JavaScript module at compile time,
       which B allows.
     - The classic ops keep their legacy edges, as PR1b kept `div`'s.
   - **`f64_signbit`** (one `f64`, `int` result 0/1). The frontend then
     prints `-` before `write_f64_js` when a zero's sign bit is set, which
     reproduces `util.inspect`'s `-0`. It is Lowered everywhere, including
     BEAM (OTP 27 keeps `-0.0` distinct; test with a `<<S:1, _/bits>>` binary
     match).

   **Then 6e itself:**
   - **Lowering.** `javascript-iir-compiler` lowers `console.log(a, …)` to
     the ops below, in place of the VM-only `call_builtin js_console_log`:
     each argument through `f64_signbit` and `write_f64_js`, `putchar 32`
     between arguments, and `putchar 10` at the end. Arithmetic uses the
     `f64_*` ops. The ReferenceError builtins become
     `trap "Trap.ReferenceError"` (renamed `Trap.Unbound` by LANG83 PR7d),
     a new closed kind, so rows use
     `StdoutThenTrap` for the TDZ and not-defined cases.
   - **`run_module`** keeps its captured sink by registering `write_f64_js`
     and `putchar` into the same buffer.
   - **lang-aot.** `Language::JavaScript` (`javascript`, `js`, `.js`)
     resolves `--lang javascript@<edition>` through 6d's
     `compile_source_at` and `resolve_release`. `has_release_inventory` and
     `MATRIX_LANGUAGES` gain JavaScript.
   - **Rows.** `lang_matrix` gets a row for each case on each of 6d's two
     IIR-identity class representatives, es2016 and es2021, checked against
     host node v22.
   - **Claim.** B(`es-number-log`) for es2016–es2025 only when every row
     passes on all nine backends, with BEAM's compile-time refusal counting
     as allowed.

   **6e result (2026-10-25).** Landed, with these divergences from the plan:
   - **Printing `-0` needs a zero test, not only the sign bit.** The plan
     said "each argument through `f64_signbit` and `write_f64_js`", but
     `-` belongs only before a *zero* whose sign bit is set (`-2.5` already
     prints its own `-`). No registry op compares floats on every backend:
     the JIT keeps float registers away from `cmp_*` (the function would
     silently fall back to the interpreter) and BEAM's `cmp_eq` is exact.
     So the test reads two sign bits, as integers: `s = f64_signbit x`,
     `t = f64_signbit (f64_add x, 0.0)`, and `putchar '-'` behind
     `jmp_if_false (cmp_gt s, t)`. IEEE rounds `-0 + +0` to `+0` and keeps
     every other non-NaN value, so `s > t` holds for `-0` alone; a NaN's
     sign is not observable (LANG83 PR6c) and every IEEE backend returns
     `x + 0`'s NaN operand unchanged, so no `-NaN` appears. A literal is
     never `-0`, so a literal, or a binding initialized straight from one,
     skips the test.
   - **BEAM runs the literal-only modules.** Because of that skip,
     `console.log(42)` emits no `f64_*` arithmetic, and BEAM lowers it
     (`f64_signbit`, `write_f64_js`, `putchar` are all lowered there). Of the
     38 rows, the 11 literal-only rows declare all eight columns; the 27
     with arithmetic declare the seven IEEE columns, and BEAM refuses them
     at compile time with `UnsupportedOps` naming only `f64_*` arithmetic
     (`javascript_rows_pass_the_lang83_check_on_all_nine_backends`).
     A literal can still be non-finite: `1e999` is `Infinity`. An Erlang
     float cannot hold that, so the BEAM validator refuses a non-finite
     `f64` constant at compile time. It used to accept the constant and
     leave the failure to the loader. This came from the 6e security review.
     The same review closed a second gap: `decode_number` now refuses
     spellings that Rust's float parser would accept but no edition can lex,
     such as `-0`, `inf` and `NaN`. Those could only arrive in a tree forged
     through `compile_ast`.
   - **`Trap.ReferenceError` is a built-in `Trap.*` leaf, id 7**, not a
     `LANGUAGE_TRAP_KINDS` entry (LANG83 PR7d later renamed it
     `Trap.Unbound` and retired that table): an unbound name is not JavaScript's alone
     (Python's `NameError`, a Lisp's unbound variable). `twig_runtime.c`'s
     kind table gains it. A trap ends straight-line code, so the compiler
     drops every instruction after it (the function still ends with its
     exit status, `const 0` and an `i64` `ret`; a `ret_void` `main` read
     back as `[]` on BEAM, which CI caught), and records V8's message (`ReferenceError: z is not
     defined`) for `run_source`, since the IIR does not name the binding;
     `run_module` alone reports `trap: Trap.ReferenceError` (since PR7d,
     `trap: Trap.Unbound`).
   - **No `StdoutThenTrap` rows in `PROGRAMS`.** The `es-number-log` corpus
     has no failing case, and the rows are exactly the sweep's boundary
     set, so the two ReferenceError programs (undeclared, TDZ) are checked
     on every column by a separate test,
     `javascript_reference_errors_trap_after_output_on_every_available_backend`.
   - **Rows include the default edition.** The boundary set is every case on
     each class representative (es2016: 12, es2021: 14) plus every case on
     the default es2020 (12), as for Ruby and Python: 38 rows, 277 cells.
   - **No display-range refusal.** The VM-only builtin refused numbers
     outside `1e-6..1e21`; `write_f64_js` is `String(x)`, so `1e21` prints
     `1e+21` as node does.
   - **Bindings take their value without a `mov`.** `let x = 2` renames the
     `const` to write `js.x` directly; the JIT keeps float registers away
     from `mov`, so a copy would send the script to the interpreter tier.
     Every row's `main` compiles to JIT bytecode and, run compiled, prints
     the expected line
     (`javascript_rows_compile_and_run_on_the_jit_without_its_interpreter_fallback`).

   *Evidence.* On this host the 38 rows ran on native x86-64, LLVM (clang),
   WASM, JVM (JDK 21), VM and JIT, 228 cells, all agreeing with host node
   v22.22.0. CLR and BEAM have no toolchain here: every row's textual IL is
   emitted, every literal-only row lowers to BEAM bytes and every other row
   is refused by BEAM at compile time; CI executes both columns. Following
   the Ruby and Python precedent, `backend_status` claims `es-number-log`
   for es2016–es2025 (`check --matrix`: 38 cells direct, 92 by IIR class).

   **Since LANG83 PR7c-js (2026-10-26)** the IIR names no language, so
   `write_f64_js` and the `x + 0` sign test above are history. The compiler
   writes `String(x)` into the module as `__js_write_number`, built from
   `f64_class`/`f64_signbit`/`f64_digits`/`f64_exp10`, and every
   `console.log` argument calls it. The `-0` test is
   `f64_signbit x > f64_class x`. `main` now calls a function, so it runs on
   the JIT's interpreter tier; the JIT test above became
   `javascript_rows_run_with_only_main_interpreted_by_the_jit`.
   (#23695: the generic JIT compiles `call`, so the helpers compile; `main`
   passes floats in its calls and stays interpreted.)
   The rows' output and columns are unchanged (LANG83 "What PR7c-js
   landed"). LANG83 PR7e then removed `write_f64_js` from the registry and
   all nine backends; the rows did not change (LANG83 "What PR7e landed").
6. **Later.** E7 goals replace the F10 approximation for full JavaScript.

### Twig and McCarthy Lisp: rewrite to walk `GrammarASTNode`

Both are rewritten incrementally, one construct family per PR. The gate is
**IIR identity**: for every program in the existing test corpus and
`lang_matrix`, the CST-walking compiler emits IIR byte-identical to the
current pipeline. The old path is deleted once identity holds across the whole
corpus.

- `twig_parser::Program` stays for its 13 dependent crates (twigc, the type
  checker, SIR11, and others), but not on the IIR path.
- The Twig type-check pre-pass (TW05-B) currently consumes the typed AST.
  See [Open questions](#open-questions).
- **Twig done** in `twig-ir-compiler` 0.46.0, as one PR rather than the
  planned 6–10. The compiler takes `parse_to_ast`'s `GrammarASTNode`
  (`compile_ast`, `compile_ast_with_externs`,
  `compile_ast_with_externs_and_globals`). It reads the tree through borrowed
  one-level views: `ExprNode::kind`, plus lazy child cursors and no owned
  tree. Sugar is expanded on the fly: `'x` ≡ `(quote x)`, and
  `(define (f x) …)` ≡ `(define f (lambda (x) …))`. Free-variable capture
  runs over the CST (C1.7). `check_cst` mirrors `ast_extract.rs` and raises
  the same errors in the same order. The IIR-identity gate was a diff of the
  `Debug` dumps of the old and new compilers' output. It covered 7,343 inputs
  (every string literal in the twig crates and `lang-aot`, every `.tw` file,
  and edge cases) through three entry points, and 42,704 mutated hand-built
  trees. The only differences were 4 errors that moved from the harness's
  parse step into `compile_ast`, with the same text. `twig-module-driver`
  hands the compiler the CST.
- **The TW05-B gate after the rewrite.** The compiler passes the CST to
  `twig_type_checker::check_cst_with_globals` and consumes only `ok` and the
  `(line, column)`-keyed diagnostics, which gate emission and never feed it.
  The checker still lifts the tree to `Program` internally: open question 2,
  option 2, now isolated inside `twig-type-checker`.
- McCarthy Lisp's `extract_program` is replaced by borrowed views over the
  CST. **Done** in `mccarthy-lisp-iir-compiler` 0.9.0, as one PR: the
  compiler takes `parse_to_cst`'s `GrammarASTNode` (`compile_ast`), reads
  `'X` and `list_body` children as cons structure through borrowed cursors
  (no owned tree), runs capture analysis over the CST (C1.7), and keeps the
  extractor's error cases in a validation pass. IIR identity was checked by
  diffing the old and new compilers' output over every string literal in
  the McCarthy and `lang-aot` test sources plus a hand-written edge-case
  corpus. `extract_program` and `LispExpr` stay public for other consumers.

### Python and Perl: make release selection real

- **Perl.** `perl-lexer` and `perl-parser` compile every non-pending pair
  through the deduplicating generator; today the versioned pairs are only
  loaded from disk in tests. Add `compile_source_at`. Before `DEFAULT_RELEASE`
  can move off the unversioned pair, a `perl5.38.0` pair grounded in tag
  `v5.38.0` replaces the bounded LANG81 execution grammar. The 117 partial
  pairs all cover `pl-decimal-print`, so they can reach `I(pl-int-print)` as
  soon as the corpus exists.
- **Python.** Inventory the releases. Add per-release pairs for the subset,
  earliest first. The existing minor-line pairs (`python3.12.*` and the
  others) are not tagged releases. They stay, for the legacy
  `parse_python(source, "3.12")` API only, until the per-release pairs of
  their line exist, and are then deleted. They are never selectable through
  the release API.

**Phase 4a result (2026-10-20).** Perl's default release is declared on all
eight executable `lang_matrix` columns and passes the LANG83 check on all
nine backends, and release selection is real in the frontend. CLR and BEAM
execute in CI; the authoring host had no `dotnet` or `erl`.

- `grammar-tools generate-rust-compiled-grammars perl` uses the generic
  release-family path that Ruby R0 introduced (`RustReleaseFamilySpec`). It
  reads the release list from `releases.csv` by header name, compiles every
  non-pending pair, canonicalizes each (line numbers zeroed, source name
  blanked), and emits one `g_<12 hex of SHA-256>` module per distinct
  grammar. The 117 checked pairs collapse to 5 token and 2 parser tables.
  Generated: `SUPPORTED_RELEASES` (the 117), `INVENTORY` in the parser table
  (`(release, grammar_stage)` for all 776 rows), `token_grammar(release)` /
  `parser_grammar(release)` returning `None` for pending and unknown IDs,
  `grammar_class(release)`, and `unversioned_token_grammar()` /
  `unversioned_parser_grammar()` for the LANG81 pair, which is never
  reachable as release `""`. Perl's pre-schema inventory has no
  `grammar_stage` column until phase 2b, so its family declares
  `StageSource::DerivedFromStatus`: the stage is derived by the migration
  rule above (`pending` → `none`, otherwise `P`); 2b removed that stopgap
  once the column existed. Every family's reader
  refuses quoted rows, field-count mismatches, unsafe or duplicate IDs, and
  unknown statuses or stages.
- `perl_iir_compiler::compile_source_at(source, release, module_name,
  &FrontendBudgets)` resolves `release` in `release.rs` (exact IDs only, no
  version ordering), then lexes and parses with that release's tables. Typed
  `FrontendError` variants: `UnknownRelease` (with up to five
  longest-prefix suggestions, caller text truncated to 64 characters with
  control characters escaped),
  `ReleaseNotAvailable { stage: "pending" }`, `Budget`, `Lex` and `Parse`
  (line and column), `Unsupported` (rule plus start and end span). All name
  the release. `compile_source` delegates with `None`.
- `print` lowers to `call_builtin write_i64`; the Perl-only `pl_print_int`
  builtin is gone, so the module holds only LANG83 registry builtins and
  ungated scalar ops (`const`, `neg`, `add`, `sub`, `mul`, `ret_void`).
- `Language::Perl` (`--lang perl`/`pl`, `.pl`) compiles with
  `compile_source_at(.., None, ..)`. Eleven `lang_matrix` rows declare all
  eight executable columns. `perl_rows_agree_with_the_host_perl_oracle`
  checks every expectation against the host `perl` (v5.38.2 locally), and
  `perl_rows_pass_the_lang83_check_on_all_nine_backends` runs
  `check_module_for` on all nine backends. The matrix WASM host and VM/JIT
  runners gained `write_i64` on the shared ordered sink.
- Per release: every one of the 117 checked releases lowers the frontend's
  corpus to IIR identical to the default's and runs it on vm-core. Tests also
  show the releases differ where their sources say they do: a CR is a lex
  error under 5.003_26 and whitespace under 5.004_72, and a 251-digit literal
  lexes under 1.000 but not under 5.004_72. The per-crate tests pin the
  compiled tables against the inventory and against each pair parsed fresh,
  which acts as the regeneration check for this family.

Divergences from this spec, deferred deliberately:

- `DEFAULT_RELEASE` was `Release::Unversioned`, not an inventory ID, so C4.1
  and C4.4 were not met for a compile that named no release. A
  `perl5.38.2` partial pair already existed whose token and parser grammars
  equal the unversioned pair apart from comments. *Resolved in 4b: the owner
  chose to build the `perl5.38.0` pair this section asks for.*
- `IIRModule` had no `release` field, and lang-aot had no
  `compile_source_to_iir_at`, `--lang perl@<release>` or `UnknownRelease` /
  `ReleaseNotAvailable` variants. *Resolved in 4b.*
- No `ReleaseProfile`: the integer `print` subset has no semantic difference
  between releases. The first profile comes with the first construct that
  needs one.
- `/`, `%` and `int()` are not in the subset, so 4a emits no
  `i64_div_floor`/`i64_mod_floor` and no matrix row traps. Perl's `/` is
  float division and needs the LANG83 float family.
- The CI `rust-grammar-regen-check` job does not list `perl`; the crate
  tests above stand in for it. The 117 pairs are not yet swept across the
  backends (4c), and `subsets.csv`/`iir_status` wait for phase 2b.

**Phase 4b result (2026-10-20).** Every Perl compile now resolves to an
inventory release, including one that names none, and the release is
selectable and recorded end to end.

- **Default release.** `DEFAULT_RELEASE` is `5.38.0` (`DEFAULT_RELEASE_ID`),
  a new partial pair built the LANG82 way from the `v5.38.0` tag's own
  blobs, retrieved 2026-10-20 through a blob-less fetch of the tag: tag
  object `f47267bec5921b10a8cc16545c9fdf11972c5f2d`, commit
  `76298ae68aa7796f0ffc05095b127d23f4b2de8f`, `perly.y`
  `c0c09092c5e9305af5638535effebf18ea62cfe3`, `toke.c`
  `1f81b3614c9a186468098cb15216c1dfe7ab3f2c`, `keywords.h`
  `feae6f6dce7ac861ac1ca207c097e51209a2191b`, `parser.h`
  `46d6a19c7b1e8638c26ceaa8b30dfa3e75b8f62c` (blob IDs re-hashed locally
  with `git hash-object`). The pair's rules and what grounds each are in its
  header and in LANG82. The decisive difference from the unversioned pair is
  `scan_num`'s 250-digit decimal bound (`tokenbuf[256]` minus six reserved
  bytes), which `perl.tokens` lacked. Its rules equal 5.004_72's, so the
  generator puts both in one table class (118 pairs, still 5 token and 2
  parser tables). The `releases.csv` row is `partial` (LANG82 header; the
  LANG84 columns wait for 2b). `v5.38.2` has the same three syntax blobs, so
  the host `perl` v5.38.2 oracle runs the same tokenizer and grammar.
- **C4.5.** `perl_iir_compiler::Release` is a newtype over one checked
  inventory ID, obtainable only from `resolve_release` or `DEFAULT_RELEASE`.
  `Release::Unversioned` is gone, so the IIR path cannot reach `perl.tokens`
  or `perl.grammar`. Those stay for `tokenize_perl`/`parse_perl`.
- **C4.1.** `interpreter_ir::IIRModule` has `release: Option<String>`.
  `compile_ast_at` sets it. All 161 struct literals elsewhere in the
  repository (14 crates, doc examples included) name `release: None`.
- **Selection API.** `lang_aot::compile_source_to_iir_at(language, release,
  source, module_name)`, with `compile_source_to_iir` delegating with `None`.
  `LanguageRequest { language, release }` and `LanguageRequest::parse`
  split `--lang perl@<release>` on the first `@`. Every `compile_file_to_*`
  entry point takes `impl Into<LanguageRequest>`, so the CLI's release
  reaches every emit mode. New `LangAotError::UnknownRelease { language,
  release, nearest }` and `ReleaseNotAvailable { language, release, stage }`
  are mapped from the frontend's variants. Release text is bounded to 64
  characters, and control characters are escaped before it is echoed.
- **C8.** `perl_iir_compiler::cst` names every rule, token type and spelling
  the compiler dispatches on (`CST_RULES`, `CST_TOKEN_TYPES`,
  `CST_TOKEN_SPELLINGS`), and the compiler uses those constants.
  `tests::cst_contract` checks every checked release's compiled grammar
  against them and parses the corpus into exactly the destructured shapes.
- **C5.** `tests::hostile_probes` re-runs the test binary as a child (77
  probes over the default, 1.000 and 5.004_72). The parent fails on a signal
  (verified by planting an unbounded-depth parse, which the child reported as
  SIGABRT), on a non-zero exit, or on a missing completion marker. It kills
  a child still running after 600 s, and it clears `RUST_MIN_STACK` so the
  probes run on the default test stack.
- **Security review.** A sibling session reviewed the change and found
  nothing exploitable: three low and three informational findings, all
  addressed. `LangAotError`'s `Display` neutralizes release text a caller
  built itself, without escaping twice. `Language::parse` bounds what it
  echoes. New tests show that lex errors never echo control or bidi
  characters, and that near-miss release spellings are `UnknownRelease`.

Divergences from this spec in 4b:

- **C4.4.** CI cannot assert a non-empty `iir_status` for the default yet.
  Perl's `releases.csv` kept the LANG82 header until the 2b migration, and
  since 2b its `iir_status` is `-` until 4c proves stage I. The
  tests assert instead that `DEFAULT_RELEASE_ID` is a checked
  (non-pending) row with compiled tables and resolves to itself.
- **C8.** "Every release whose `iir_status` is non-empty" is read as every
  checked release, for the same reason. The shape assertions run on the
  frontend's own corpus, because `code/grammars/perl/corpus/` waits for 2b
  and 4c.
- **Selection API.** `Language::parse` does not split on `@`.
  `LanguageRequest::parse` does, because `Language` is a `Copy` enum used as
  a value and as a key in tests. The source-level helpers
  (`compile_source_to_llvm`, `_wasm`, `_jvm`, …) still take a plain
  `Language` and use the default release. Release-aware code calls
  `compile_source_to_iir_at` and then the `compile_iir_to_*` entry point. A
  release for a language with no inventory is `UnknownRelease` (empty
  `nearest`), not a separate variant.
- **`IIRModule.release` is not serialised.** The binary format stays 1.1,
  and `deserialise` yields `None`, as for the transient profiling fields.
  Carrying it would need a format bump that the other IIR readers must
  accept first.
- **C5 budgets.** The 16,384-item CST budget, which the compiler applies to
  every tree including source-derived ones, also bounds flat operator
  chains and statement lists: about 2,000 terms compile and 20,000 are a
  typed `Unsupported`. The compiler folds `{ }` repetitions iteratively and
  allocates no nested tree, so no separate 512-term spine budget applies.
- **Known gap, not fixed here.** `perl5.38.2` has the same `toke.c` blob as
  5.38.0 but keeps an unbounded `INT`. `perl5.44.0` and `perl5.45.3` also
  have unbounded `INT` rules, and their evidence is pod files, not
  `toke.c`. Correcting them is a separate LANG82 follow-up.

**Phase 4c (release sweep).** B(`pl-int-print`) for the checked releases,
bounded per [CI bounding](#ci-bounding):

- **Corpus.** `code/grammars/perl/corpus/pl-int-print/` holds the eleven
  `lang_matrix` programs as positive cases, a CRLF layout case, and negative
  cases whose category is the same under every checked release. Every case
  has a `.cite`. `.expect` holds the exact stdout plus one final LF that is
  not part of it (Perl's `print` subset never writes a newline).
- **Profiles.** `perl-iir-compiler/src/profiles.rs` defines the
  `ReleaseProfile`s the `profile` column names, mapped from exact IDs only.
  The one semantic switch the subset needs is the sign of a computed zero.
  Before PERL_PRESERVE_IVUV, Perl evaluates `+`, `-`, `*` and unary minus on
  C doubles, so `-0` and `0 * -3` are IEEE negative zeros, and whether
  `print` shows `0` or `-0` depends on the release's constant folding and on
  the platform's `printf`/`Gconvert` (pinned sources in `profiles.rs`). Under
  that profile the compiler tracks each value's zero sign and refuses to
  print a negative zero (`Unsupported`), so a program whose output the
  release does not pin down never compiles. Cases that print one carry
  `.reject@<profile>`.
- **Sweep.** `perl-iir-compiler/tests/release_sweep.rs` compiles every case
  under every checked release, groups the releases into IIR-identity classes
  (releases whose outcome, IIR digest or rejection, is the same for every
  case; the `release` field is not serialised), and compares the result with
  the committed `code/grammars/perl/release_classes.csv`
  (`PERL_RELEASE_SWEEP_WRITE=1` rewrites it). A class's `class` cell is the
  first 16 hex digits of the SHA-256 of its whole outcome vector; a case the
  release does not accept is `rejected`. `tests/release_subsets.rs` proves
  stage I for every release whose `iir_status` claims the subset.
- **Matrix.** `lang_matrix`'s `Prog` gains `release` and `case`. The eleven
  Perl rows name `5.38.0` and their case; new rows run every case each class
  representative accepts, on all eight executable columns.
- **CSV.** `iir_status`, `backend_status` and `profile` are filled for every
  release the sweep, the stage-I test and `check --matrix` prove.

**Phase 4c result (2026-10-20).** All 118 checked Perl releases claim
`pl-int-print` at stages I and B in `releases.csv`, and every claim is
proven by a named test or by `check --matrix`.

- **Corpus.** 12 positive and 7 negative cases. The positive cases are the
  eleven 4a matrix programs plus `crlf_layout` (byte-exact in git through a
  `-text` attribute; under the repository's `eol=lf` it would otherwise be
  normalized on commit). The negative cases are refused with the same
  category under every release: `Parse` for a decrement, an octal literal,
  `print 1;` and a missing `;`, and `Unsupported` for three out-of-range
  values. Every `.cite` names host `perl` v5.38.2, and the stage-I test
  checks every `.expect` and every negative case's recorded Perl behaviour
  against it.
- **Profiles.** `perl_nv` (114 releases: 1.000 to 5.004_05, 1.0.15, 1.0_16)
  and `perl_iv` (5.38.0, 5.38.2, 5.44.0, 5.45.3), with the pinned sources
  (tag, commit, file and line, read 2026-10-20) in `profiles.rs`. Fact 1:
  every non-zero value and every positive zero prints as its exact decimal
  integer in every checked release (doubles hold these integers exactly,
  and `%.20g`, `Gconvert(.., DBL_DIG, ..)` and `%ld` print them exactly).
  Fact 2: the negative zero is where releases differ, so `perl_nv` refuses
  to print one. `zero_and_negation.reject@perl_nv` records that refusal.
- **Sweep.** Three classes, which differ only in the cases they accept.
  Every release that accepts a case lowers it to the same IIR digest.

  | Representative | Members | Not accepted |
  | --- | --- | --- |
  | `1.000` | 41 (`perl_nv`, CR is whitespace) | `zero_and_negation` |
  | `5.003_26` | 73 (`perl_nv`, CR is a lex error through 5.004_71) | `zero_and_negation`, `crlf_layout` |
  | `5.38.0` | 4 (`perl_iv`) | — |
- **Matrix.** 33 Perl rows (12 cases on 5.38.0, 11 on 1.000, 10 on
  5.003_26), 264 cells. `check --matrix` reports 118 claims: 33 cells
  direct, 1,196 by IIR class and 187 not applicable. Every runner compiles
  with the row's release, and the full non-ALGOL aggregate passes with the
  change. CLR and BEAM ran only in CI; the authoring host had no `dotnet`
  or `erl`.
- **The INT follow-up from 4b is fixed.** `perl5.38.2` is a mechanical copy
  of `perl5.38.0` (identical syntax blobs). `perl5.44.0` and `perl5.45.3`
  bound `INT` at 1018 digits, because `tokenbuf` grew to
  `256 * MAX_UNICODE_UTF8_BYTES` bytes after 5.38. See LANG82.
- **C4.4 and C8 now hold as written.** The default `5.38.0` claims
  `iir_status` (`the_default_release_claims_pl_int_print`). "Every release
  whose `iir_status` is non-empty" is now the same set as every checked
  release, which is what `cst_contract` walks.
- **Security review.** A sibling session reviewed the change: verdict PASS,
  no finding above low, all fixed. `release_inventory.py` now takes profile
  names only from `name: "<id>"` fields of a `profiles.rs` (matching any
  word let `pub` or a comment word pass as a profile), refuses two overrides
  for one profile, a corpus file over 64 KiB and a CR not followed by LF.
  The sweep's write switch fails the run that writes and refuses CI. The
  Rust corpus readers repeat the checker's path and symlink rules. Every
  claiming release must run a baseline case. The CRLF case and its
  `.gitattributes` line are pinned. The host-`perl` oracle runs each corpus
  file with a cleared environment, a scratch directory, no stdin and a
  timeout.
- **Merge fix.** The 4b hostile probes counted a one-instruction `ret_void`
  epilogue. Since 4a's `main` returns `i64` 0 (`const 0; ret`), the epilogue
  is two instructions.

Divergences from this spec in 4c:

- **Classes are per release, over the whole corpus.** "CI bounding" groups
  releases by "the hash of the produced IIR". 4c takes that hash over a
  release's outcome for every case, an IIR digest or `rejected`, so a class
  is the set of releases that are identical for every case. `class` holds
  that 16-hex digest for each case the release accepts. The checker's
  per-case representative is therefore the class's first release.
- **Boundary releases.** The default release is a representative, so it
  runs on every column. The newest release (5.45.3) does not get rows of
  its own. It is in the default's class, and the class's identical IIR
  stands for it. There is no nightly tier: all three representatives run on
  every PR, at 33 rows.
- **`perl_nv` is conservative for 5.001 to 5.004_05.** In those releases a
  folded integral `double` constant becomes an IV, so `print(-0)` most
  likely prints `0`. The profile still refuses every negative zero rather
  than depend on which side of the folding changes each untagged
  development release falls (5.000 has no fold to IV, and 5.005 stops
  folding `OP_NEGATE` results).
- **No `Lex` category among the negative cases.** I(S) names `Unsupported`
  or `Parse`. The 250/251-digit boundary is not a corpus case because its
  category depends on the release: `Parse` where `INT` is bounded,
  `Unsupported` in the unbounded early pairs. It stays in the unit tests
  and the hostile probes.
- **`cst_contract`'s shape assertions still use the frontend's own
  corpus**, not `corpus/pl-int-print/`. The two hold the same programs.
- **CI triggering.** A change confined to `code/grammars/perl/` (the corpus,
  `releases.csv`, `release_classes.csv`) maps to no package. On such a
  change the contracts job's `check --matrix` runs, but `release_sweep` and
  `release_subsets` run only when a Perl crate changes. A path gate for
  them is a follow-up.

### Python phase 7a: `py-int-print` on every backend

Phase 7a is the first Python slice on the release path. It is a new subset,
`py-int-print`, beside LANG79's float pilot (`py-float-print`), which keeps its
own API and its legacy minor-line grammar until LANG83's float formatting
lands (7b/7c).

**The subset.** A module of `print` statements over integer arithmetic:

```python
print(1 + 2 * 3)          # 7
print(-7 // 2, )          # -4   (floor division; trailing comma allowed)
print(-7 % 2); print()    # 1, then an empty line
print(1_000 * (2 - 5))    # -3000 (`_` separators where the release lexes them)
```

- Statements: `print(<expr>)` with exactly one positional argument (an
  optional trailing comma), or `print()`. Statements are separated by
  NEWLINE or `;` (a trailing `;` is allowed). Blank lines, `#` comments, a
  `\`-newline continuation, and newlines inside parentheses are trivia, as
  CPython's tokenizer makes them.
- Expressions: decimal integer literals, parentheses, unary `+` and `-`, and
  binary `+ - * // %` at Python's precedence (`* // %` above `+ -`, unary
  above both), all left-associative.
- Everything else is a typed error: a lexer error for tokens the release's
  partial `.tokens` does not lex (strings, floats, hex/octal/binary
  literals), a parse error for shapes its `.grammar` does not admit, and
  `Unsupported` for shapes it parses but the subset excludes (`/`, which gives
  a float, a callee other than `print`, keyword or multiple arguments,
  `print(...)` used as a value, and literals outside `i64`).

**Semantics and lowering.** Every value is an `i64`; the compiler emits only
LANG83 registry ops plus the ungated `const` and `ret`:

| Python | IIR |
| --- | --- |
| literal | `const` (a literal outside `i64` is `Unsupported`) |
| `a + b`, `a - b`, `a * b` | `i64_add_ovf`, `i64_sub_ovf`, `i64_mul_ovf` |
| `-a` | `i64_neg_ovf` |
| `+a` | no instruction (`int.__pos__` is the identity) |
| `a // b`, `a % b` | `i64_div_floor`, `i64_mod_floor` |
| `a // -1`, `a % -1` (divisor known to be `-1`) | `i64_neg_ovf a`, `const 0` |
| `print(a)` | `call_builtin print_i64 a` |
| `print()` | `call_builtin putchar 10` |
| end of module | `const 0`, `ret` (`main` returns `i64`) |

- Python integers are unbounded; this subset's are not. Where CPython would
  produce an `int` outside `[-2^63, 2^63-1]`, the program stops with
  `Trap.Overflow` after the output so far, never a wrapped value. This is a
  stated divergence from CPython. Promoting to a bignum on that trap is
  later work (LANG83 PR4: "bignum promotion is a frontend decision made by
  catching it, once traps are catchable").
- A zero divisor stops the program with `Trap.DivZero` after the output so
  far, as CPython's `ZeroDivisionError` does.
- The divisor `-1` is folded. `a // -1 == -a` and `a % -1 == 0` hold for
  every integer, so the compiler emits those forms when it knows the divisor
  is `-1`. That keeps `i64::MIN // -1` and `i64::MIN % -1`, the two operands
  a machine divide faults on, away from every backend's divide: the first
  becomes `i64_neg_ovf i64::MIN`, which traps `Trap.Overflow` (CPython's
  answer, 2^63, is outside `i64`); the second becomes `0`, CPython's answer.
- Python evaluates a call's argument before `print` writes, so a trap inside
  the argument prints nothing for that statement.

**Releases.** `py-int-print` needs `print` as a function and `//`, so it
starts at Python 3; the first Python 3 tag is 3.0a1. Phase 7a writes a
materialized `python<release>.tokens`/`.grammar` pair for:

| Release | Why | Oracle |
| --- | --- | --- |
| 3.0a1 | earliest tag with a Python 3 grammar | pinned historical source: `Grammar/Grammar`, `Parser/tokenizer.c`, `Objects/longobject.c`, `Python/bltinmodule.c` at the tag |
| 3.11.17 | host `python3.11` | host interpreter, plus pinned source |
| 3.12.3 | host `python3.12` | host interpreter, plus pinned source |
| 3.13.16 | host `python3` and `DEFAULT_RELEASE` | host interpreter, plus pinned source |
| 3.16.0a1 | newest inventory row | pinned historical source |

`3.0` and `2.7` cannot have release pairs yet: their file names would be
`python3.0.*` and `python2.7.*`, which are the legacy minor-line pairs. Python
2 needs a `print` statement shape and a profile, so it is a later slice.

Every pair is `partial`, stage `P`, `grammar_subset` `py-int-print`. The token
file of each lexes the subset's neighbourhood: the release's operators,
keywords (`Lib/keyword.py` at the tag), names, and decimal integers. It does
not lex strings, floats, imaginary numbers or non-decimal integers. The
grammar files keep `python3.12.grammar`'s rule names for the rules the subset
uses (`file`, `statement`, `simple_stmt`, `small_stmt`, `expression`, `arith`,
`term`, `factor`, `primary`, `suffix`, `arguments`, `argument`, `atom`,
`paren_expr`, `paren_body`), so C8 can check them. They omit precedence levels
that the subset never reaches, so each parenthesis costs 8 rule levels
instead of about 18, and later subsets add those levels by name. The one known
lexical difference inside the subset is PEP 515's `_` digit separator (3.6):
3.0a1 lexes `1_000` as an error, as CPython 3.0a1 rejects it.

All five rows name profile `py3` and claim `iir_status` `py-int-print`.
`backend_status` is claimed for 3.13.16, the release the matrix rows compile.

**Crates.**

- `grammar-tools` compiles `python` as a release family. The legacy
  minor-line pairs are still embedded, behind a separate `legacy_versions`
  module that the release selector cannot reach.
- `python-lexer` exposes `releases::{token_grammar, grammar_class,
  SUPPORTED_RELEASES}`. `python-parser` gains the release API:
  `parse_python_at`, `tokenize_python_at`, `resolve_release`,
  `FrontendBudgets`, `PythonFrontendError`, and `DEFAULT_RELEASE = "3.13.16"`.
  The legacy `tokenize_python`/`parse_python(source, "3.12")` API is
  unchanged.
- `python-iir-compiler` gains `compile_source_at(source, release,
  module_name, &FrontendBudgets)`, `compile_cst`, `profiles.rs`, and
  `run_source_at`. These compile `py-int-print`. LANG84 asks the existing
  `compile_source` to delegate to `compile_source_at`. Here it cannot,
  because `compile_source` is LANG79's float pilot. It keeps its signature,
  its behaviour and its legacy 3.12 grammar until the float subset moves to
  release pairs.
- `lang-aot`: `Language::Python` (`python` or `py`, `.py` files) compiles
  through `compile_source_at(.., None, ..)`. `lang_matrix` gets `py-int-print`
  rows on all eight executable columns, `StdoutThenTrap` rows for
  `Trap.DivZero` and `Trap.Overflow`, and an oracle test against host
  `python3` 3.13.

**Corpus and oracles.** `code/grammars/python/corpus/py-int-print`: each case
is `<name>.py` with either `<name>.expect` or `<name>.reject`, plus a
`<name>.cite`. `<name>.reject@<release>` names a release where an otherwise
accepted case must be refused, with its category. That is how
`int_underscores` records that 3.0a1 refuses it. For an `Overflow` case the
`.expect` comes from the subset definition, not from CPython; the oracle test
checks instead that host CPython prints the expected prefix and then an
integer outside `i64`.

**Status (7a, 2026-10-20).** Landed as planned above, with these results and
decisions:

- **Pairs and evidence.** The five pairs, `pair-evidence.csv`, and the README
  section "Release pairs" in `code/grammars/python/`. Three token classes:
  3.0a1 (no `_`, 33 keywords, 45 operators); 3.11.17 (47 operators, no `!`);
  and 3.12.3 = 3.13.16 = 3.16.0a1 (48). There is one grammar class. Stage G
  is `grammar-tools validate` on each pair, and generation now always
  validates release pairs. Stage P is `python-parser`'s `release_probes`.
  `tokenize_differential` checks the three host releases' token tables
  against the exact token streams that CPython 3.11.17, 3.12.3 and 3.13.16's
  own `tokenize` recorded for six fixtures. Kinds, spellings and 1-based
  positions all match.
- **Generator.** `python` is a release family. Its six minor-line pairs are
  embedded in a separate `legacy_versions` module that no release ID
  reaches, so `parse_python(source, "3.12")` is unchanged. The CI regen gate
  covers `python-lexer` and `python-parser`.
- **Stage I** is `cargo test -p python-iir-compiler --test release_subsets`.
  It runs 36 corpus cases on each of the five releases on vm-core, comparing
  stdout and trap kind; for 3.0a1 `int_underscores` is a `Lex` error by its
  `.reject@3.0a1` override. It also checks C7, the `profile` column against
  `profiles.rs`, and IIR identity across all five releases. The host-CPython
  oracle checks every case under 3.11.17, 3.12.3 and 3.13.16, and they all
  agree. C8 is `cst_contract`, C5 `hostile_release`, and C2/C4.5 `iir_path`.
- **Backends.** `Language::Python` has 18 `lang_matrix` rows, one per accepted
  corpus case, on all eight executable columns, and `check_module_for`
  passes on all nine. The `StdoutThenTrap` matrix support is the same code as
  phase 5a's, ported unchanged so the two branches merge cleanly. Locally,
  native x86-64, LLVM, WASM, JVM, VM and JIT executed all 108 of their
  Python cells, 54 of them trapping with the right stdout and kind. CLR and
  BEAM execute in CI only, because the authoring host had neither `dotnet`
  nor `erl`. The JIT column runs printing functions on the vm-core tier (the
  known matrix limitation, VM-078d).

Decisions and deviations:

- **`compile_source` does not delegate to `compile_source_at`.** It is
  LANG79's float pilot and keeps the legacy `"3.12"` grammar. LANG84 C4.5
  ("the IIR path MUST NOT use the unversioned pair") holds for the release
  path; the float pilot is a separate, older path that moves in 7b/7c.
- **A lean subset grammar.** Rule names are `python3.12.grammar`'s, but the
  precedence levels the subset never reaches are left out, so the release
  parser admits more than 15 nested parentheses under the 190-level cap
  where the legacy grammar admits 9.
- **No folding of constants into `const`.** Every operation is emitted and
  checked at run time. The one exception is a divisor known to be `-1`,
  which is folded to `i64_neg_ovf` or `const 0`, as planned.
- **Not in 7a:** `IIRModule.release`, `compile_source_to_iir_at`,
  `--lang python@<release>`, the lang-aot `UnknownRelease` and
  `ReleaseNotAvailable` variants, and matrix rows on releases other than
  the default. These are the shared lang-aot release API (phases 4b and 5b).
  Phase 4b landed that API with Perl as its only inventory language, and
  phase 7b slice 1 (below) adds Python to it.

**Phase 7b, slice 1 (release selection).** Python joins the lang-aot release
API exactly as Ruby does in 5b slice 1, in the same change:

- `python-iir-compiler` records the resolved ID in `IIRModule.release`, from
  `compile_source_at` and `compile_cst` alike.
- `Language::has_release_inventory` lists Python, so `--lang
  python@3.0a1` … `python@3.16.0a1` compile against exactly that release and
  `--lang python` against `DEFAULT_RELEASE` (`3.13.16`).
- `python@3.13` is `UnknownRelease` with up to five suggestions;
  `python@3.12.2` (a row with no grammar pair) is `ReleaseNotAvailable` with
  the reason `no grammar pair: grammar_stage none`. All five paired releases
  have an IIR profile, so Python has no pair-without-profile row today; the
  frontend's `no IIR profile: …` reason covers one if it appears.

**Phase 7b, slice 2 (release sweep)** is phase 5b slice 2's change for
`py-int-print`, made in the same change:

- **Sweep.** `python-iir-compiler/tests/release_sweep.rs` sweeps the five
  claiming releases in `releases.csv` order (3.0a1, 3.12.3, 3.13.16,
  3.11.17, 3.16.0a1, which is date order) into
  `code/grammars/python/release_classes.csv`.
  `PYTHON_RELEASE_SWEEP_WRITE=1` rewrites the file under the same rules as
  Ruby's. A cell is `rejected` only when a `.reject@<release>` override
  says so and the compile error has the category it names. The one such
  override is `int_underscores.reject@3.0a1`: PEP 515 separators arrived in
  3.6. Any other refusal of a positive case fails. 3.0a1 refuses one case,
  so its outcome vector differs and it is expected to be a class of its own.
- **Matrix.** The eighteen default-release rows (3.13.16) stay.
  `include_str!` rows run every case each class representative accepts.
  `python_rows_run_their_corpus_case` checks the rows against the boundary
  set. `python_rows_are_py_int_print_corpus_cases` keeps its "every case
  has a row" direction for the default release's rows. The LANG83 check
  compiles each row at its release.
- **CSV.** `backend_status` gains `py-int-print` for 3.0a1, 3.11.17, 3.12.3
  and 3.16.0a1 once `check --matrix` covers them.
  `the_default_release_claims_py_int_print_on_the_backends` changes from
  "only the default claims B" to "B is claimed by exactly the releases that
  claim I".

The result (two classes, 53 rows, B for all five releases) is recorded
with 5b slice 2's, under "Phases 5b and 7b slice 2 result" in the Ruby
section above.

7c is the rest of the 7b/7c row in the phase table: Python 2, more
releases, and the float subset.

**Phase 7c, slice 1 (Python 2: `py2-int-print`).** This slice brings the
first Python 2 releases onto the release path. It adds a new subset,
`py2-int-print`: py-int-print's integer arithmetic, spoken in Python 2's
syntax and meaning. It is a separate subset rather than a profile of
`py-int-print`, because the two disagree on what the same text means.
`print(1, 2)` is a call with two arguments in Python 3 and a tuple in
Python 2, `print()` writes `()` in Python 2, and `/` is a different
operator. A shared corpus would need an override on almost every case.

```python
print 1 + 2 * 3           # 7
print -7 / 2              # -4   (classic division on ints floors)
print -7 // 2; print      # -4, then an empty line
print (1 + 2) * 3         # 9    (a parenthesised atom, not a call)
```

- **Statements.** `print <expr>` or a bare `print`, separated by NEWLINE or
  `;`, with an optional trailing `;`. The trivia are py-int-print's: blank
  lines, `#` comments, `\`-newline, and newlines inside parentheses.
- **Expressions.** py-int-print's, plus `/`: decimal integer literals,
  parentheses, unary `+ -`, and binary `+ - * / // %` at Python's
  precedence, all left-associative.
- **Refused.** The grammar admits Python 2's print item list, so these
  compile errors are typed `Unsupported`:
  - `print a, b`, which writes `a b`;
  - `print a,`, which writes no newline.
  - **Why refuse them?** Both set the stream's *softspace* flag, and CPython 2
    flushes a pending softspace as `\n` before it reports an uncaught
    exception (`Py_FlushLine` in `PyErr_Display`, `Python/pythonrun.c`). So
    `print 1, 1/0` writes `1\n`, not `1`.
  - **What it needs.** Lowering that faithfully needs a trap handler, which
    LANG83 does not have yet.
  - **Parse errors** (the release grammar does not admit them): `print >>f, x`,
    `print()` (an empty tuple), a parenthesised tuple, and everything else
    py-int-print's grammar refuses.
  - **Lexer errors:** an octal literal (`010`), a `long` suffix (`1L`), a
    `_` separator, and `00`.
- **Semantics.**
  - **`/` is classic division.** On two ints it is floor division. At both
    tags, `Objects/intobject.c` `int_classic_div` (`nb_divide`) and
    `int_div` (`nb_floor_divide`) go through `i_divmod`, which adjusts a
    truncated quotient down when the signs differ. The profile records this
    as `Slash::Classic`, and the compiler lowers `/` exactly like `//`,
    including the `-1` divisor fold.
  - **A zero divisor** raises `ZeroDivisionError` ("integer division or
    modulo by zero"), giving `Trap.DivZero` after the output so far.
  - **Integers outside `i64`.** A result outside `i64` is promoted to `long`
    in CPython: `int_add` and friends call `PyLong_Type`'s slot, and
    `i_divmod` returns `DIVMOD_OVERFLOW` for `LONG_MIN / -1`. Here it gives
    `Trap.Overflow`, the same stated divergence as py-int-print.
  - **`print <expr>`** evaluates the expression, then writes `str()` of it and
    `\n` (PRINT_ITEM, PRINT_NEWLINE), so a trap in the expression writes
    nothing for that statement. A bare `print` writes `\n`. This lowers to
    py-int-print's `print_i64` and `putchar 10`. There are no new IIR ops.
- **Releases.** Two tags get a pair. The file stems `python2.2.*` and
  `python2.7.18.*` do not collide with the legacy minor-line pair
  `python2.7.*`. Both are `partial`, stage `P`, and claim `py2-int-print`
  under profile `py2`. Their evidence rows go in `pair-evidence.csv`.

  | Release | Why | Oracle |
  | --- | --- | --- |
  | 2.2 | the first final release with `//` (PEP 238: `DOUBLESLASH` in `Parser/tokenizer.c`, `'//'` in `Grammar/Grammar` `term`) | pinned historical source |
  | 2.7.18 | the last Python 2 release | pinned historical source |

  There is no host `python2`, so both rest on the tags' own `Grammar/Grammar`,
  `Parser/tokenizer.c`, `Lib/keyword.py`, `Objects/intobject.c`,
  `Python/ceval.c` (PRINT_ITEM, PRINT_NEWLINE) and `Python/pythonrun.c`.
  Their blob IDs are in `pair-evidence.csv` and the profile's doc comment.
  Each `.cite` names its oracle as `pinned historical source`.
- **Tokens.** Each tag's operator table comes from `PyToken_OneChar`,
  `TwoChars` and `ThreeChars`: 44 operators in 2.2 (including `<>` and the
  backquote) and 45 in 2.7.18, which adds `@`. The keywords come from
  `kwlist`: 29 in 2.2 and 31 in 2.7.18, which adds `as` and `with`. `print`
  is a keyword in both. Integers are decimal only: `[1-9][0-9]*` or a single
  `0`, closed by `\b`, so octal, `L` suffixes and `_` are lexer errors (a
  narrowing; none is read differently).
- **Grammar.** The rule names stay python3.12.grammar's (C8). The one new rule
  is `print_stmt = "print" [ expression { COMMA expression } [ COMMA ] ]`, and
  `small_stmt = print_stmt | expression`. Rules a profile adds are listed in
  `python-iir-compiler`'s `PROFILE_RULES`, so `cst_contract` checks them for
  the releases of that profile only.
- **Crates.**
  - `python-iir-compiler` gains:
    - `PY2` (`Slash::Classic`);
    - `subset_for(profile)`, which maps py3 to `py-int-print` and py2 to
      `py2-int-print`;
    - the `print_stmt` walk, chosen by tree shape;
    - classic `/`.
  - The corpus tests run every subset declared in `subsets.csv` for its
    claiming releases.
  - `release_sweep.rs` writes the py2 releases' classes into
    `release_classes.csv`.
  - `lang-aot` needs no new code, because `--lang python@2.2` and
    `python@2.7.18` resolve through the shared release API.
  - `lang_matrix` gets `py2-int-print` rows on each py2 class representative,
    on every executable column. `backend_status` claims the subset for the
    releases whose class those rows cover.
- **Not in this slice:**
  - multi-item and trailing-comma `print`, and `print >>`, which need
    catchable traps or a stream model;
  - octal and `long` literals;
  - Python 2 releases other than these two;
  - the float subset.

**Status (7c slice 1, 2026-10-24).** Landed as planned above.
- **Pairs and inventory.** The `python2.2` and `python2.7.18` pairs are two
  token classes and one grammar class. `pair-evidence.csv` gains three
  columns (`intobject_c_blob`, `ceval_c_blob`, `pythonrun_c_blob`), which are
  `-` for the py3 rows. Both rows claim `py2-int-print` at stage B, and
  `check --matrix` reports Python 7 claims (72 cells direct, 55 by IIR class).
- **Stage I.** The corpus has 19 accepted cases (nine trap) and 19 refused
  cases (Lex, Parse and Unsupported), all checked on both releases.
- **Oracle.** There is no host `python2`, so each `.cite` names the pinned
  source. As an independent check of the arithmetic, every accepted case is
  translated to Python 3 (`print X` → `print(X)`, `/` → `//`) and run on host
  `python3` (`py2_corpus_agrees_with_host_python3_after_translation`). On
  ints the translation is exact, and the five overflow cases print the bigger
  integers each `.cite` records.
- **Sweep and matrix.** The release sweep finds one Python 2 class,
  {2.2, 2.7.18}, represented by 2.2. `lang_matrix` has 19 rows on 2.2 on
  every column, bringing Python to 72 rows and 576 cells. Locally, native,
  LLVM, WASM, JVM, VM and JIT ran all of their cells. CLR and BEAM run in CI
  only, because the authoring host has neither `dotnet` nor `erl`.
- **Divergences from the plan:** none. `subset` became a field of
  `ReleaseProfile`, not a separate `subset_for` function.

**Phase 7c, slice 2 (Python 2 integer literals; four more releases).**
This slice widens `py2-int-print` to every integer spelling Python 2 gives an
`int` or `long` value that fits `i64`, and adds four release pairs, one per
lexical change the two integer subsets can observe.

```python
print 010, 0x1F                 # refused: multi-item print (slice 1)
print 010                       # 8   (a leading 0 means octal in Python 2)
print 0x1F + 0X10L              # 47  (hex; L makes a long, str() drops the L)
print 0o17 + 0b101              # 20  (2.6 and later only, PEP 3127)
print 7L / 2                    # 3   (classic division floors on longs too)
```

- **Literal forms (`py2` pairs).** From each tag's `tok_get`
  (`Parser/tokenizer.c`) and its number parser (`parsenumber` in
  `Python/compile.c` at 2.2 and 2.4, `Python/ast.c` at 2.6 and 2.7.18;
  `PyOS_strtoul`/`PyOS_strtol` and `PyLong_FromString` with base 0):

  | Form | 2.2, 2.4 | 2.6, 2.7.18 | Value |
  | --- | --- | --- | --- |
  | decimal `[1-9][0-9]*`, `0` | yes | yes | decimal |
  | octal `0[0-7]+` (incl. `00`) | yes | yes | base 8 |
  | hex `0[xX][0-9a-fA-F]+` | yes | yes | base 16 |
  | `0[oO][0-7]+`, `0[bB][01]+` | no (lexer error) | yes | base 8, base 2 |
  | any of the above + `l`/`L` | yes | yes | the same value, as a `long` |

  `str()` of a `long` has no `L` (`long_str`; only `repr` adds it), so
  `print 1L` writes `1`, and in `i64` a `long` behaves exactly like an
  `int`: the arithmetic is the same, classic `/` floors (`long_classic_div`
  through `l_divmod`), and a result outside `i64` traps `Trap.Overflow`, the
  existing stated divergence (CPython keeps the bigger long).
- **Refused.** A literal whose magnitude exceeds `i64::MAX` stays
  `Unsupported`, which also sidesteps the one spelling the four releases
  read differently: at 2.2 a hex or octal literal between `LONG_MAX` and
  `ULONG_MAX` is a *negative* int (`(long) PyOS_strtoul`), while 2.4 and
  later make it a positive long (PEP 237). Lexer errors, as the releases'
  own tokenizers report them: `08`, `0178` (a decimal digit after a leading
  `0`), `0o8`, `0b2`, `_` separators; also, as narrowings, `0x` with no
  digits (2.2 and 2.4 lex it and `parsenumber` reads it as the int `0`)
  and a literal followed directly by a name character.
- **Releases.** Four new pairs, each `partial`, stage `P`, with an evidence
  row in `pair-evidence.csv` (blob IDs of the files above):

  | Release | Profile | Why |
  | --- | --- | --- |
  | 2.4 | `py2` | PEP 237 hex/octal semantics (outside `i64`, so the subset reads it as 2.2 does); adds `@` |
  | 2.6 | `py2` | PEP 3127 `0o`/`0b` literals; adds `as`/`with` keywords |
  | 3.5.10 | `py3` | the last 3.x final before PEP 515: `1_000` is an error; adds `@=` |
  | 3.6.0 | `py3` | the first release with PEP 515 `_` separators |

  The py3 subset's literals stay decimal (`py-int-print` never had hex or
  octal), so 3.5.10 lexes like 3.0a1 and 3.6.0 like 3.12.3. Their tokenizers
  also list `<>` (the `barry_as_FLUFL` easter egg), which the parser rejects
  without the future import, so both pairs lex it and the grammar refuses it.
- **Compiler.** A new `ReleaseProfile` field, `int_literals`, picks the
  decoder: `py3` keeps today's decimal-with-`_` decoder (a leading-zero
  spelling stays refused), and `py2` decodes the table above. Which prefixes
  a release admits is decided by its lexer; the decoder accepts every
  Python 2 spelling, because no spelling means different values in two
  Python 2 releases inside `i64`.
- **Tests and oracle.** New `py2-int-print` cases for each form, with
  `.reject@2.2` and `.reject@2.4` for `0o`/`0b`, plus negative cases for the
  refusals above. `int_underscores` gains `.reject@3.5.10`. There is no host
  `python2`: the translate-to-Python-3 oracle rewrites `010` to `0o10` and
  drops the `L` suffix, both exact on the values in the subset. The release
  sweep reruns, and the matrix gains rows on any new identity-class
  representative.
- **Not in this slice:** multi-item and trailing-comma `print` and
  `print >>` (catchable traps), more releases, and the float subset (waits on
  LANG83 PR6c).

**Status (7c slice 2, 2026-10-25).** Landed as planned above.
- **Literals.** `ReleaseProfile::int_literals` (`Decimal` for `py3`,
  `Python2` for `py2`) selects the decoder. The four `py2` pairs lex each
  spelling in the table above as one `INT` token; the 2.2 and 2.4 pairs have
  no `0o`/`0b`. The 2.2 and 2.7.18 pairs were widened in place, and their
  `pair-evidence.csv` notes now name the number parsers.
- **Pairs and inventory.** 2.4, 2.6, 3.5.10 and 3.6.0 claim their subset
  at stage B. Eleven Python releases now compile to eight token classes and
  two grammar classes. `check --matrix` reports Python 11 claims: 100 cells
  direct, 118 by IIR class, and 4 not applicable.
- **Stage I.** `py2-int-print` has 49 cases (24 accepted, ten of which trap),
  checked on all four Python 2 releases. `py-int-print` has 36 cases on
  seven releases, with `int_underscores.reject@3.5.10`.
- **Oracle.** The translate-to-Python-3 oracle rewrites `0NNN` to `0oNNN` and
  drops the `L`. It agrees on all 24 accepted cases.
- **Sweep and matrix.** The sweep finds four classes:
  - {3.0a1, 3.5.10}, represented by 3.0a1;
  - {3.6.0, 3.12.3, 3.13.16, 3.11.17, 3.16.0a1}, represented by 3.6.0, which
    replaces 3.12.3 as its first member in date order;
  - {2.2, 2.4}, represented by 2.2;
  - {2.6, 2.7.18}, represented by 2.6, split off by `pep3127_literals`.

  `lang_matrix` moves the 18 rows from 3.12.3 to 3.6.0, adds 4 rows on 2.2,
  and runs the whole 24-case corpus on 2.6. Python is now 100 rows and 800
  cells. Locally, native, LLVM, WASM, JVM, VM and JIT ran 600 cells, 282 of
  which trapped as expected. CLR and BEAM run in CI only.
- **Divergences from the plan:** one correction. The plan said that 2.2 and
  2.4 read `0x` as the float `0.0`. Their `PyOS_strtoul` consumes the prefix
  and finds no digit, so they read it as the int `0`. The fix is in the
  plan's text above. The pairs refuse `0x` either way.

**Phase 7c, slice 3 (`py-float-print`: floats on the Python 3 releases
whose `print` writes `repr`).** LANG83 PR6c (IEEE `f64_add`/`f64_sub`/
`f64_mul`/`f64_div`/`f64_neg`, merged) and PR6a (`write_f64_py`) are what the
float subset waited on. This slice moves floats onto the release path.

```python
print(7 / 2)            # 3.5    true division of two ints (PEP 238)
print(0.1 + 0.2)        # 0.30000000000000004   repr: shortest round trip
print(1 + 0.5)          # 1.5    the int is converted (PyLong_AsDouble)
print(-0.0, end="")     # refused: keyword arguments (as in py-int-print)
print(-0.0)             # -0.0
print(1e308 * 10)       # inf    float * never raises
print(1.0 / 0)          # Trap.DivZero (ZeroDivisionError: float division by zero)
print(7.5 // 2)         # refused: float `//` and `%` (no LANG83 op yet)
```

- **The subset.** `py-float-print` (the name LANG79 gave its pilot) becomes
  a LANG84 release subset: `py-int-print` plus float literals, `/` as true
  division, and `int`/`float` mixing in `+ - * /` and unary `+ -`, with a
  float printed as `repr`. Its corpus, `corpus/py-float-print/`, holds the
  float cases only; the int cases stay in `py-int-print`. A release that
  claims both lists both: `iir_status` and `backend_status` become
  `py-int-print;py-float-print`, and `grammar_subset` names the larger one,
  `py-float-print`. LANG79's pilot (`compile_source`, `run_source`) keeps its
  API, its legacy `"3.12"` grammar and its own tests. It is not a claim of
  `py-float-print`: it predates the corpus model, and its bindings, NameError
  and multi-argument `print` are later slices of the release subset.
- **Which releases.** The six `py3` releases whose `str(float)` is `repr`:
  3.5.10, 3.6.0, 3.11.17, 3.12.3, 3.13.16 and 3.16.0a1 (`float_repr` is
  `tp_str` since 3.2; `Objects/floatobject.c` at v3.5.10 lines 1849/1855).
  **Not** 3.0a1: its `float_str` formats with `PREC_STR` 12 (`%.12g`,
  `Objects/floatobject.c` at v3.0a1 lines 285–299), so `print(1/3)` writes
  `0.333333333333`, a layout no LANG83 writer has. **Not** Python 2: every
  2.x `str(float)` is `%.12g` too. Both wait for a `write_f64_py_str12`-style
  writer (a LANG83 addition, not this slice).
- **Profiles.** A new field `ReleaseProfile::floats` (`Floats::Repr` or
  `Floats::None`). `py3` keeps the six releases above and gets `Repr`.
  3.0a1 moves to a new profile `py30` (`Floats::None`, otherwise as `py3`),
  because the difference is semantic, not lexical (C2): its lexer could
  never be the only guard, since `7 / 2` lexes in every release. `py2` gets
  `Floats::None`. A profile now names a *list* of subsets (`subsets`):
  `py3` → `py-int-print`, `py-float-print`; `py30` → `py-int-print`;
  `py2` → `py2-int-print`. Under `Floats::None` a `FLOAT` token (from a
  forged `compile_cst` tree) and a true `/` stay `Unsupported`.
- **Lexing (the six pairs).** One `FLOAT` token, before `INT`, from each
  tag's `tok_get` (`Parser/tokenizer.c`, `Parser/lexer/lexer.c` at 3.13.16
  and 3.16.0a1): a digit part `D` is `[0-9]+` at 3.5.10 and
  `[0-9](?:_?[0-9])*` from 3.6.0 (PEP 515); a float is `D.D?E?`, `.D E?` or
  `D E`, with `E` = `[eE][+-]?D`. Leading zeros are allowed in a float
  (`00.5`, `0123e1`), unlike an int. A second definition, `D.` aliased to
  `FLOAT`, accepts a trailing-dot literal before a non-word character
  (`print(1.)`), which the first, `\b`-terminated pattern cannot. Not lexed:
  imaginary literals (`1j`, `1.5j`), hex floats (Python has none).
  Narrowings (each rejects): a float running into a name character
  (`1.5if`), as for `INT`.
- **Grammar (the six pairs).** `atom = INT | FLOAT | NAME | paren_expr`.
  3.0a1's and the `py2` pairs are unchanged.
- **Lowering.** Each value has a static type, `int` (`i64`) or `float`
  (`f64`), known at compile time because the subset has no variables.

  | Python | IIR |
  | --- | --- |
  | `1.5`, `.5`, `1e16`, `1_0.5` | `const 1.5 : f64` (correctly rounded, as `PyOS_string_to_double`) |
  | `int + float` (any order), `- *` | `int_to_real` on the int, then `f64_add` / `f64_sub` / `f64_mul` |
  | `float + float`, `- *` | `f64_add` / `f64_sub` / `f64_mul` |
  | `a / b` (any types) | `int_to_real` on each int, then `f64_div` |
  | `a / b`, `b` is `±0` | `trap "Trap.DivZero"`, then the `f64_div` (dead) |
  | `-x` (float) | `f64_neg` (so `-0.0` is `-0.0`) |
  | `+x` (float) | nothing: `float.__pos__` is the identity |
  | `print(x)` (float) | `call_builtin write_f64_py, x`, `putchar 10` (since LANG83 PR7c-py: `call __py_write_float, x`) |
  | `a // b`, `a % b` with a float | `Unsupported` |

  - *Why the zero test is at compile time.* CPython's `float_div` (and
    `long_true_divide`) raise `ZeroDivisionError` on a zero divisor;
    `f64_div` never traps (PR6c). Every value is known while lowering, so
    the compiler knows when a divisor is `±0` and emits LANG83's `trap`
    there; the program stops after its earlier output, as CPython does.
    Known float values are computed with Rust's IEEE `f64` ops, the same
    binary64 arithmetic the PR6c ops specify.
  - *Why `int / int` above 2^53 is refused.* `long_true_divide` returns the
    correctly rounded quotient of the exact integers. When both operands
    are at most 2^53 in magnitude it takes the fast path `(double)a /
    (double)b`, which is exactly `int_to_real` then `f64_div`. Above that,
    converting first rounds twice and can differ, so such a division is
    `Unsupported` (the operands are known).
  - *Why a literal that overflows is refused.* `1e400` is `inf` in CPython,
    but a non-finite `const` has no LANG83 contract (BEAM's literal table
    cannot hold one). `1e308 * 10` reaches `inf` through `f64_mul` instead.
  - *Mixing.* `float + int` converts the int with `PyLong_AsDouble`, which
    rounds to nearest even, as `int_to_real` does (`cvtsi2sd`, `l2d`,
    `conv.r8`, `f64.convert_i64_s`, `sitofp`). An int expression inside a
    float one keeps its checked `i64` ops, so `(2**62 * 4) * 1.0` still
    traps `Trap.Overflow` (the subset's stated divergence; the example is
    corrected in the status note below).
- **Backends.** Every op above is LANG83. BEAM lowers `write_f64_py`,
  `int_to_real` and `trap` but refuses the PR6c arithmetic at compile time
  (`UnsupportedOps`, which stage B allows), so a row with float arithmetic
  declares the seven IEEE columns and a literal-only row all eight.
- **Tests and oracle.** New `py-float-print` corpus (positive cases with
  `.expect` and `.cite`, negative cases for every refusal above, a
  `.reject@3.5.10` for `_` in a float). The oracle is the host
  interpreters 3.11.17, 3.12.3 and 3.13.16; 3.5.10, 3.6.0 and 3.16.0a1 rest
  on the pinned source (`float_repr` as `tp_str`, `long_true_divide`'s fast
  path, `float_div`'s zero check). `py-int-print`'s `reject_float` and
  `reject_true_division` leave that corpus: they compile on the six
  releases now, and 3.0a1's refusal of both is pinned in
  `release_lowering.rs`. The release sweep adds `py-float-print` (two
  classes are expected: 3.5.10, without `_`, and the five from 3.6.0), and
  `lang_matrix` runs the corpus on the default release and on each class
  representative.
- **Not in this slice:** float `//`, `%` and `**`; comparisons; multi-item
  `print`; bindings and NameError (LANG79's remaining features); floats on
  3.0a1 and Python 2 (a `%.12g` writer); literals that overflow to `inf`.

**Status (7c slice 3, 2026-10-25).** Landed as planned above.
- **Pairs.** The six `py3` token files gain `FLOAT` and
  `FLOAT_TRAILING_DOT -> FLOAT`; their grammars admit `FLOAT` as an `atom`
  and now form one grammar class, apart from 3.0a1's. The stage-P probes add
  11 float probes (parse on the six, fail on 3.0a1), three `_`-in-a-float
  probes (from 3.6.0) and 11 malformed spellings that every Python 3 release
  refuses (`1j`, `1._5`, `1e`, `1..5`, `1.5if`, `1.real`, …).
- **Profiles and inventory.** `ReleaseProfile` gains `floats` and turns
  `subset` into `subsets`; `py30` (3.0a1) is new. 3.0a1's row changes only
  its profile. The six other Python 3 rows have `grammar_subset`
  `py-float-print` and claim `py-int-print;py-float-print` at I and B.
  `check --matrix` reports Python 17 claims: 138 cells direct, 157 by IIR
  class, 5 not applicable.
- **Stage I.** `py-float-print` has 24 cases (13 accepted, five of which
  trap; 11 refused: five `Unsupported`, three `Lex` and three `Parse`), checked on all six releases and against host CPython 3.11.17,
  3.12.3 and 3.13.16. `py-int-print` loses `reject_float` and
  `reject_true_division` (now 34 cases); 3.0a1's refusal of both is pinned
  by `release_3_0a1_refuses_floats_and_true_division`.
- **Sweep and matrix.** The float sweep finds the two expected classes,
  represented by 3.6.0 and 3.5.10; the integer classes are unchanged.
  `lang_matrix` runs 38 float rows (13 on 3.13.16, 13 on 3.6.0, 12 on
  3.5.10): the five literal-only rows on all eight columns, the 33 others
  on the seven IEEE columns. Python is now 138 rows and 1,071 cells.
  Locally, native, LLVM, WASM, JVM, VM and JIT ran all 228 float cells
  (828 Python cells in all, 372 of which trapped as expected); CLR and
  BEAM run in CI only. The VM and JIT harnesses now capture
  `write_f64_py` into the ordered output buffer.
- **Divergences from the plan:** two notes, no change of design.
  - The generic JIT declares `int_to_real` `Refused(INTERPRETER_TIER_ONLY)`,
    so a float row that widens an int runs on the JIT column's interpreter
    tier (as every printing function's JIT cell already does);
    `python_rows_pass_the_lang83_check_on_all_nine_backends` pins that this
    is the JIT's only refusal. Lowering `int_to_real` in `GenericCirJit` is
    separate backend work.
  - The plan's example of an int overflow inside a float expression used
    `**`, which the subset does not have; the corpus case
    `overflow_inside_float` writes `(9223372036854775807 + 1) * 1.0`.

**Since LANG83 PR7c-py (2026-10-26)** the IIR names no language, so the
`write_f64_py` lowering above is history. The compiler writes `repr(float)`
into the module as `__py_write_float`, built from
`f64_class`/`f64_signbit`/`f64_digits`/`f64_exp10`, and every float `print`
is one `call` of it, then `putchar 10`. A module that prints no float is
unchanged, so the `py-int-print` and `py2-int-print` classes keep their
digests; the 77 `py-float-print` digests changed, with the same two
classes. The 38 float rows print what they printed before on every column
they ran on (828 Python cells locally, 372 trapping, as above) and keep
their columns. A float row's `main` now calls a function, so it runs on
the JIT's interpreter tier; the two call-free helpers compile
(`python_float_rows_run_with_only_main_interpreted_by_the_jit`).
Since #23695 the generic JIT compiles `call`, so every helper compiles.
The release runner's step budget is now derived from the IIR limit and a
measured 700-step dearest print (LANG83 "What PR7c-py landed"). LANG83 PR7e
then removed `write_f64_py` from the registry and all nine backends; no row
and no digest changed (LANG83 "What PR7e landed").

### Wire every IIR frontend into lang-aot

Add `Language` variants with release support for Python, JavaScript, Ruby and
Perl, and for Maple, Reduce, Wolfram, Axiom, Derive and MacroNib. Maxima waits
for its own grammar. Each variant comes with at least one `lang_matrix` row on
its default release.

### Preprocessor dialects

MacroOct and MacroNib run a hand-written directive layer (`dialect.rs`, about
1,309 and 208 lines) on the PREP01 `source-preprocessor` engine before the
base language's GL and GP. LANG84 classifies a PREP01 dialect as a
**preprocessor**: a separate language layer, not a lexer or parser for the
target language. It is permitted only under all of the following conditions:

- its output feeds the base language's compliant GL and GP unchanged
- it does not emit IIR
- an IIR-identity test (already present in
  `macrooct-iir-compiler/tests/iir_identity.rs`) ties the dialect to its
  hand-expanded base program

A later PREP spec MAY move directive syntax into its own
`.tokens`/`.grammar` pair. LANG84 does not require it.

## Release inventories to create

| Language | Directory | Approximate rows | Source of truth | Cross-check |
| --- | --- | --- | --- | --- |
| Ruby | `ruby/` | ≈1,196 tags: ≈178 final teeny (`vX_Y_Z`/`vX.Y.Z`, latest `v4.0.7`), 853 patch-level (`vX_Y_Z_P` → `X.Y.Z-pP`), ≈96 preview/rc | `git ls-remote --tags https://github.com/ruby/ruby` | ruby-lang.org `/en/downloads/releases/`; tags that are not releases are excluded with reasons |
| Rust (RS01 amendment) | `rust/` | 158 tags (13 pre-1.0, 3 pre-releases, 142 1.x); 1.100.0 when tagged; 351 (release, edition) pairs then | `git ls-remote --tags https://github.com/rust-lang/rust`; `release-0.1` … `release-0.7` excluded as aliases; nightly and beta-channel builds are not releases and are out of scope (RS01 §1.1) | `RELEASES.md`; 1.0.0-beta from the release announcement |
| Python | `python/` | ≈677 tags: ≈301 final, the rest a/b/c/rc | `git ls-remote --tags https://github.com/python/cpython` | python.org/downloads; the earliest tag (0.9.x line) is recorded as found |
| Perl | `perl/` | 776 rows exist | pinned `perlhist.pod` plus annotated tags (LANG82) | Reconcile against 272 `vX.Y.Z`, 120 RC and ≈90 legacy `perl-*` tags. Every tag maps to a row or an excluded-with-reason line |
| JavaScript | `ecmascript/` | 29: ECMA-262 editions 1, 2, 3, 5, 5.1, 2015–2026 (17; ES4 abandoned and excluded with reason) and Netscape/Mozilla JavaScript 1.0, 1.1, 1.2, 1.3, 1.4, 1.5, 1.6, 1.7, 1.8, 1.8.1, 1.8.2, 1.8.5 (12) | ECMA archive PDFs (editions 1–5.1), tc39/ecma262 tags `es2016`…`es2026`, MDN and SpiderMonkey release notes and source | The repo has no pairs for es2, es5.1, es2026 or any Netscape version |
| Dartmouth BASIC | `dartmouth_basic/` | editions 1–7 | Dartmouth manuals (archived scans) | — |
| ALGOL 60 | `algol/` | 1960, 1963, 1976 | the reports | ALGOL 58 and 68 are separate languages (open question) |
| COBOL | `cobol/` | 60, 61, 61-ext, 65, 68, 74, 85, 2002, 2014, 2023 | CODASYL and ANSI/ISO standards | — |
| Maxima | `maxima/` | Maxima git tags | SourceForge git | — |
| Maple, Wolfram (Mathematica), REDUCE, Derive, Axiom/FriCAS, Macsyma | each | vendor versions or tags | vendor release notes; REDUCE and FriCAS repositories | Evidence is weaker for proprietary systems; rows may stay `pending` until evidence exists |

Inventory PRs are CSV and README only. Every row starts at `grammar_status`
`pending` unless a pair already exists and has been checked.

**Phase 2a result (2026-10-20).** Every row in the three new inventories is
`pending`, stage `none`.

- `ruby/` has 1,189 rows. Seven of the 1,196 tags are excluded: branch, freeze
  and CVS-import markers, plus one conversion artifact. Most tag-only patch
  levels date from their tag commit, marked `?`. `v1_9_0_N` keeps the upstream
  tarball spelling `1.9.0-N`, not `-pN`.
- `python/` has 657 rows. The 20 excluded tags are retired-branch heads.
  Thirteen releases with NEWS entries but no tags are listed in the header.
- `ecmascript/` has 29 rows. The existing `es*` pairs do not cite their
  sources, so they have not reached stage G.

Each directory README gives the date sources, the lineage rules (`line`,
`branch-point`, `curated`) and the remaining gaps.

## Phased roadmap

Only one implementation PR is active at a time (LANG78 practice). The sizes
are rough estimates of reviewed diff size, not counting regenerated
`_grammar.rs` or CSV rows.

| Phase | PR(s) | Content | Size |
| --- | --- | --- | --- |
| 1 | 1 | This spec, plus cross-links from LANG78 and LANG82 | doc only |
| 2 | 2a | `releases.csv` and README for Ruby (1,189 rows), Python (657) and ecmascript (29), plus the first `release_inventory.py check` and its CI hook | ~1,900 CSV rows, ~200 lines of prose, ~400 lines of checker and tests |
| | 2b | **Done:** `subsets.csv` scaffolding, Perl CSV schema migration (including the perl-parser tests that match `,partial` row endings), `--matrix` | ~600 lines |
| | 2c | `release_evidence.py` (blob-ID capture per release) | ~400 lines |
| 3 | 3.1 | E1 line/column guards (+ F-spec) | ~800 lines Rust + tests |
| | 3.2 | Ruby R0: `ruby<earliest…>` partial pairs for `rb-int-puts`, mechanically materialized from evidence; differential tests. **Landed for 0.49, 0.50, 3.3.5–3.3.7** (see the Ruby status above) | ~600 lines + pairs |
| | 3.3 | E2 pair-kind stack and depth-guarded push/pop; delete the JS template special case | ~1,200 lines |
| | 3.4 | E3 conditional skip (optional Wolfram/Derive hook removal) | ~400 lines |
| | 3.5 | E4 capture-then-literal-match | ~1,000 lines |
| | 3.6 | Ruby R1–R3 | ~800 lines per slice |
| | 3.7 | E5 deferred bodies; Ruby R5 | ~1,000 + ~600 lines |
| | 3.8 | E6 adjacency predicates and ASI | ~800 lines |
| | 3.9 | E7 goal-directed lexing and binding predicates (largest; may split into lattice and bindings) | ~2,500 lines over 2–3 PRs |
| | 3.10 | Ruby R4, R6; delete the `ruby-lexer` state machine | ~1,500 lines |
| 4 | 4a–4c | **Perl on all backends** (= LANG83 PR3, after LANG83 PR1b). **4a done:** compile versioned pairs (deduplicating generator); `compile_source_at`; `print` → `write_i64`; `Language::Perl`; matrix rows. **4b done:** default on the inventory release `5.38.0` (new pair grounded in tag `v5.38.0`); `IIRModule.release`; lang-aot release API; `cst_contract`; child-process hostile probes. **4c done:** `pl-int-print` corpus, `ReleaseProfile`s, release sweep (3 IIR-identity classes), `Prog.release`/`case`, I and B for all 118 checked releases. Fastest win, because Perl is already compliant. **4d planned:** `pl-str-print` (non-interpolating `'…'`/`"…"`, `.`, `length`, `print` of strings), the first string subset, on LANG83 PR5a–PR5c; needs `STRING` tokens in the 5.38 pairs and `i64_to_str` for `.` on integers; see [LANG83 "PR5 — runtime strings"](LANG83-iir-standard-operation-registry.md#pr5--runtime-strings) | ~1,500 lines over 3 PRs |
| 5 | 5a–5b | **Ruby integer subset on all backends** (= LANG83 PR2), on R0 pairs. **5a done:** `rb_int_div` → `i64_div_floor`, `%` → `i64_mod_floor`, `puts` → `print_i64`, `StdoutThenTrap` rows; `Language::Ruby`; the IIR path drops `ruby-lexer`; I(rb-int-puts) for 3.3.5–3.3.7, B for 3.3.6. **5b slice 1 done:** lang-aot release selection (`--lang ruby@<release>`, `IIRModule.release`). **5b slice 2 done:** release sweep (one IIR-identity class, representative 3.3.5), matrix rows on it, B for 3.3.5 and 3.3.7. **5c planned:** `rb-str-puts` (`puts` of strings with Ruby's trailing-newline rule, `+`, `.length`, then `#{…}`) on LANG83 PR5a–PR5c, last of the four string subsets: blocked on R1a (parked until R4 and R6) and R2 for interpolation; needs `i64_to_str`; see [LANG83 "PR5 — runtime strings"](LANG83-iir-standard-operation-registry.md#pr5--runtime-strings) | ~1,200 lines over 2 PRs |
| 6 | 6a–6e | JavaScript CST rewrite (see above; 6c, the compiler rewrite, done in `javascript-iir-compiler` 0.3.0; 6a, the F10 table in es2015–es2024 replacing the `REGEX` deletion, done in `javascript-iir-compiler` 0.4.0). **6f planned:** `es-string-log` (string literals, `+` concatenation, `.length` in UTF-16 units, `console.log` of strings) on LANG83 PR5a–PR5c; needs a string-building `__js_number_to_string` (PR7c-js's layout over `i64_to_str`) for `"n=" + 1.5`; see [LANG83 "PR5 — runtime strings"](LANG83-iir-standard-operation-registry.md#pr5--runtime-strings) | ~3,000 lines over 5 PRs |
| 7 | 7a–7c | Python: inventory pairs for the subset, `compile_source_at`, `Language::Python`, matrix rows. The float subset depends on LANG83 float formatting; an int subset depends on the LANG83 `*_ovf` family. **7a done:** `py-int-print` on five release pairs (3.0a1 … 3.16.0a1), PR4 `*_ovf` ops, `StdoutThenTrap` rows for `Trap.DivZero` and `Trap.Overflow`, I for all five, B for 3.13.16. **7b slice 1 done:** lang-aot release selection (`--lang python@<release>`, `IIRModule.release`). **7b slice 2 done:** release sweep (two classes, representatives 3.0a1 and 3.12.3), matrix rows on them, B for all five. **7c slice 1 done:** Python 2 (`py2-int-print`: print statement, classic `/`) on 2.2 and 2.7.18, B for both. **7c slice 2 done:** Python 2 octal, hex and long literals; releases 2.4, 2.6, 3.5.10 and 3.6.0 (four classes, representatives 3.0a1, 3.6.0, 2.2 and 2.6), B for all eleven. **7c slice 3 done:** `py-float-print` (IEEE floats, true `/`, `repr` output) on the six `py3` releases, I and B; 3.0a1 moves to profile `py30`. **7c rest:** more releases, multi-item `print` (needs catchable traps), float `//`/`%`, and floats on 3.0a1 and Python 2 (a `%.12g` writer). **7d planned:** `py-str-print` on LANG83 PR5a–PR5c: 7d-1 string literals, `+`, `len` (code points), `str(int)` (`i64_to_str`); 7d-2 f-strings, which need `FSTRING_*` tokens in the 3.6+ pairs and a string-building `__py_float_to_str` (PR7c-py's layout); see [LANG83 "PR5 — runtime strings"](LANG83-iir-standard-operation-registry.md#pr5--runtime-strings) | ~2,000 lines over 3 PRs |
| 8 | 8.x | Twig CST rewrite (≈5,700-line compiler, ~6–10 PRs by construct family, IIR-identity gate; done in one, `twig-ir-compiler` 0.46.0). McCarthy Lisp CST rewrite (~3 PRs; done in one, `mccarthy-lisp-iir-compiler` 0.9.0) | large |
| 9 | ongoing | Release backfill, earliest first (Rust excepted: [Amendment RS01, R5](#r5-value-first-order-for-rust)): per-release pairs and subset status for every language; remaining inventories (BASIC, ALGOL, COBOL and others); remaining lang-aot variants | many small PRs |

Phases 4 and 5 may start once 2b (and, for Ruby, 3.2) has landed. They do not
wait for the rest of phase 3.

## Amendment RS01 (2026-11-12): Rust editions, hooks, expander, copies and order

*This section amends LANG84 for [RS01](RS01-rust-grammars.md), the
versioned Rust grammars. It changes nothing for any other language. Where it
and an earlier section disagree for Rust, this section wins.*

Rust needs five things LANG84 did not foresee: a second selection axis (the
edition), two hooks for lexical rules no regular expression can express, a
macro expander that works on token trees rather than text, an evidence basis
for releases whose parser source changes even when their syntax does not,
and permission to start with the newest releases. RS01 also applies C1 and
C2 to the Warrant WIR proof front end, which is not an IIR frontend (RS01
decision Q5); so the hook and expander rules below bind that path too.

### R1. The edition axis

A language MAY declare an **edition axis**: a second, opt-in selection input
that changes lexing or parsing within one release. Rust is the only such
language today (editions 2015, 2018, 2021, 2024).

1. **Pairs.** An edition-axis release has one materialized pair per edition
   it supports, with stem `<prefix><release>-e<edition>`
   (`rust1.85.0-e2021.tokens`). Releases from before the language had
   editions keep the plain stem (`rust0.4.tokens`). A stem is split from the
   right; a release ID ending in `-e<digits>` is refused in an edition-axis
   inventory so the split cannot be ambiguous. "No aliases" still holds:
   every (release, edition) pair is its own files.
2. **Inventory.** `releases.csv` keeps one row per release and gains an
   `editions` column (`-`, or `;`-separated editions ascending). A header
   comment declares each edition's first release
   (`# editions: 2015@1.0.0-alpha 2018@1.31.0 2021@1.56.0 2024@1.85.0`), and
   the checker derives each row's expected editions along `predecessor`
   lineage, never by date or version comparison.
3. **Uniform claims.** A row's `grammar_status`, `grammar_stage` and
   `grammar_subset` hold for **every** edition the row lists. A non-pending
   row needs both files for each of its editions; a pair file for an edition
   the row does not list is an error. Per-pair evidence goes in
   `pair-evidence.csv`, one row per (release, edition).
4. **Selection (amends C4).** The selection key is (release, edition),
   written `rust@1.85.0/2021`. An edition-axis release selected without an
   edition is a typed error (`EditionRequired`); an edition the row does not
   list, or any edition on a pre-edition release, is `UnknownEdition`. There
   is **no default edition**, ever. `DEFAULT_RELEASE` is still an exact
   release ID. A frontend that emits IIR records the edition beside the
   release (`IIRModule.edition: Option<String>`), added by the first such
   frontend; diagnostics name both.
5. **Compiled tables.** The generator's release family gains edition stems:
   `token_grammar(release, edition)` and `parser_grammar(release, edition)`.
   Content deduplication (`g_<hash>`) is unchanged and spans editions.
6. **Corpus overrides.** An override key `<x>` in `<name>.expect@<x>` or
   `<name>.reject@<x>` may also name a pair, `<release>-e<edition>`.
7. **Checker.** `release_inventory.py` learns rules 1–3 and 6 in RS01 slice
   A2. Its existing behaviour for other inventories is unchanged.

### R2. Rust C3 hooks

The C3 table lists two Rust hooks. Both are interim, and both meet the C3
criteria:

| Hook | Bounded concern | Size target | Deleted by |
| --- | --- | --- | --- |
| `rust_block_comments` (post-tokenize) | Nesting block comments. An F10 group tracks the depth declaratively; the hook only deletes the comment's tokens (and plain line comments, which are tokens in nesting releases so that a global skip cannot fire inside a block comment), and marks the next token as preceded by space for F11. It reads no source text. | under 80 lines | X1 (RS01 slice D1) |
| `rust_strip_shebang` (pre-tokenize) | `rustc`'s current shebang rule: `#!` at input start (after an optional BOM) is a shebang unless the next token after whitespace and non-doc comments is `[`. Blanks line 1 with spaces, preserving offsets. Scans only whitespace and comments. | under 100 lines | X3 (RS01 slice D1) |

Neither recognizes the language's general token set (C3 criterion 3): the
first deletes token types the lexer already classified, and the second
stops at the first character that is neither whitespace nor a comment. Both
enforce a block-comment depth budget of 256 and carry hostile probes.
*(RS01 slice A4 verified the design on the real engine. The engine's F10
`push` has no depth limit, so the first hook enforces the budget itself by
leaving an over-deep run undeleted, which the grammar then refuses, until a
`MAX_GROUP_DEPTH` check lands in the lexer. A post-tokenize hook cannot raise
an error, so an unterminated comment is a `Parse` refusal, not a `Lex` one.
RS01 section 4.3, "Verified by slice A4", has the evidence.)*

### R3. The preprocessor-dialect exception, token-tree form

[Preprocessor dialects](#preprocessor-dialects) describes a **text** layer
(PREP01). A language MAY instead have a **token-tree** layer, a macro
expander, under all of the following conditions:

1. **Grammar first.** The release grammar parses every macro invocation,
   attribute and macro definition, as token trees or structurally. The
   expander never sees characters.
2. **No parsing of its own.** Every fragment the expander must recognize
   (`$e:expr`, `$t:ty`, …) and every expansion it produces is parsed by the
   **same release's** `GrammarParser`, from a named rule (RS01 extension X4).
   The matcher MAY run a token-tree pattern interpreter (an NFA over token
   trees that commits to each fragment parse), because the language defines
   macro matching that way. Its precedence, associativity and fragment
   boundaries all come from the grammar. A matcher that parsed a fragment
   itself would be a hand-written parser and is forbidden.
3. **Typed seams.** Interpolated fragments are delimited by **declared
   synthetic tokens** (RS01 extension X5), which no source text can produce.
4. **No IIR**, and no lowering: the expander's output is CST fragments plus
   side tables (provenance, hygiene), keyed as C1.7 requires.
5. **Fail closed.** Anything the expander cannot expand without running code
   or reading files (procedural macros, compiler plugins, `include!`) is an
   opaque `Unexpanded` node, and every consumer that needs expanded code
   refuses it.
6. **Budgets** (C5): expansion depth, expanded tokens, invocation count and
   matcher work per step, each a typed `Budget` error.
7. **Identity.** An oracle test ties expansions to the language's own
   expander output (for Rust, `rustc -Zunpretty=expanded` in oracle jobs
   only).

`cfg` evaluation is not a preprocessor under this reading: it is an analysis
pass over the CST that produces a side table of stripped nodes, which C1.7
already allows.

### R4. The `semantic-copy` evidence basis

[Materialized pair per release](#materialized-pair-per-release) allows a
mechanical copy when a release's syntax blobs equal its predecessor's. Rust's
parser source changes in every 1.x minor release, even when no syntax does,
so that rule almost never applies to a 1.x minor. By owner decision
(2026-11-12) a third basis exists for Rust 1.x minors, beside `reviewed` and
`copy:<pair>`:

**`semantic-copy:<pair>`.** The pair is a copy of its predecessor's pair, and
**all three** of these hold, each recorded in `pair-evidence.csv`:

1. the release's `rustc_feature` accepted-feature list has no feature
   stabilized in this release that changes syntax (the list's blob and the
   features checked are recorded);
2. the release's `RELEASES.md` "Language" section has no grammar-visible
   entry (blob and section recorded);
3. a per-release oracle sweep with that release's pinned `rustc` agrees with
   the copied pair on the whole conformance corpus for that edition (toolchain
   SHA-256 and result digest recorded).

If any condition fails or lacks a record, the pair needs a `reviewed` delta.
Another language may adopt `semantic-copy` only through its own amendment,
which names its equivalent of the three sources.

### R5. Value-first order for Rust

Rule 4 and phase 9 say grammars are written earliest release first. **Rust
is an exception, by owner decision (2026-11-12):** the modern proof subset
comes first, then the full modern grammar in four editions, the engine
extensions, macro expansion, 1.x releases from newest to oldest, and finally
the pre-1.0 releases from oldest to newest. The reason is value: the Warrant
proof front end and the capability analyzer need a modern grammar now, and
each 1.x step backwards is a delta from a grammar already checked against an
executable oracle. Every other language keeps earliest-first.

## Open questions

1. **Typed views.** C1.6 allows borrowed, non-allocating CST views (in the
   style of rust-analyzer's typed AST over a CST). Confirm that this meets
   "the IIR compiler must walk the parse tree", or forbid views and require
   raw `GrammarASTNode` matching.
2. **The Twig type checker.** TW05-B's pre-pass consumes
   `twig_parser::Program`. Port it to the CST, or run it on the typed AST only
   as a *checker* whose results do not feed IIR emission? The second option
   would keep a typed lift beside the IIR path. *Current state
   (`twig-ir-compiler` 0.46.0):* the second option, isolated. The IIR compiler
   names no typed-AST item. It passes the CST to
   `twig_type_checker::check_cst_with_globals`, which lifts the tree inside
   the checker crate, and reads back only position-keyed diagnostics. Porting
   TW05-B to the CST would remove the last lift. That change is confined to
   `twig-type-checker`.
3. **The preprocessor exception.** Is PREP01's hand-written directive layer
   acceptable under the conditions in
   [Preprocessor dialects](#preprocessor-dialects)? *(Amendment RS01 adds a
   second, token-tree form of the exception for Rust's macro expander; this
   question still covers both.)*
4. **Release versus language identity.** Are ALGOL 58/60/68, LISP 1/1.5, and
   Macsyma versus Maxima one language with releases or separate languages?
   LANG84 assumes ALGOL 60 report revisions and LISP 1/1.5 are releases, and
   that ALGOL 58/68 and Maxima are separate languages.
5. **In-repo languages.** Twig, Nib, Oct, MacroOct and MacroNib have no
   upstream tags. Proposed: a single row named for the defining spec version,
   with `source_ref` = spec path + commit, until the language defines
   versions.
6. **Selection shorthands.** Should `ruby@2.7` resolve to the newest release
   on that line (printed in diagnostics), or should only exact IDs be accepted?
   LANG84 v1 accepts only exact IDs.
7. **Compiled-table size.** If ~100 distinct Ruby grammars make
   `ruby-parser` too large or slow to build, should eras be cargo features
   (`releases-1x`, `releases-2x`, …) with the default release always built?
8. **Mechanical materialization.** `release_evidence.py` copies pairs for
   blob-identical releases. Is that sufficient LANG82 evidence, or must each
   release still get an individual review note? *(Answered for Rust by
   Amendment RS01: blob-identical copies and, for 1.x minors, `semantic-copy`
   with three recorded conditions, by owner decision of 2026-11-12.)*
9. **Exact Ruby binding rules.** Named regex captures (`/(?<x>…)/ =~ s`
   declares `x`), `for x in`, `rescue => e`, pattern-matching captures, and
   numbered and `it` parameters need `@declare` placements. They are
   confirmed in the E7 PR against `parse.y` per release.
10. **Pre-1.0 releases.** Ruby 0.95 and the earliest Python 0.9.x releases may
    not exist as upstream tags. Are untagged but published releases in scope?
    LANG84 v1 covers tags only and records known untagged releases in the
    inventory header.
