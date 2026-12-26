# A5: Mosaic polyglot ports, CI and gates, and repo-rule compliance

Repo HEAD audited: `aade1bf9c6` (2026-12-21, shallow clone). Read-only: nothing in the repo was changed.
All probes ran from the scratchpad (`/tmp/claude-0/s/343238912769/scratchpad/`: `probe_py.py`, `probe_order.py`,
`probe_emit.py`, `probe.pl`, `probe.rb`, `rprobe/` scratch crate, `gt-target/` grammar-tools build, `gen/` regenerated grammars).
Python bytecode writes were disabled. Cargo used a scratch `CARGO_TARGET_DIR`. `git status --porcelain` was empty afterwards.

Not executed (toolchain missing or would write into the repo): Go (the module needs go 1.26, but 1.24.7 is
installed), TypeScript (`npm ci` writes node_modules into the repo), Elixir/Swift/Dart/Haskell/Lua/.NET/JVM test runs.
Where a statement depends on those, it is marked "by reading".

---------------------------------------------------------------------------------------------------

## 0. Executive summary (ranked)

1. **The polyglot front-end ports implement a retired language.** All non-Rust lexer, parser, analyzer, VM and emitter
   ports implement only the v1 `.mosaic` grammar (`code/grammars/mosaic/mosaic.{tokens,grammar}`, `component`/`slot`/`when`/`each`, spec UI00).
   Every product (Trestle/task-app, Journal, Engram, VisiCalc, Venture, Spice, photo-picker) and all 30 `code/packages/mosaic/*` packages are
   written in the newer MLL/MIL/MSL language family. That family is compiled only by the Rust `moslayout-compiler`,
   `mosmodel-compiler` and `mosstyle-compiler`, per UI13–UI16 (128 `.mll` and 189 `.msl` files are tracked). The repo has exactly **one** tracked `.mosaic` file
   (`code/packages/rust/mosaic-microbenchmark/testdata/mosaic-tree-4096.mosaic`). No polyglot port mentions
   mll/moslayout/mosstyle/mosmodel (grep, verified absent). Nothing outside these port families consumes them (§1.6).
2. **The shared grammar has drifted in 4–5 of the 8 "generated" ports, and even in the Rust reference parser.** No CI check covers `code/grammars/mosaic/**` except
   the Ruby lane. I regenerated the Rust tables with grammar-tools into the scratchpad. The committed
   `code/packages/rust/mosaic-parser/src/_grammar.rs` is stale: `enum_value` comes after `NAME` in `property_value`.
   **Measured:** the Rust `mosaic_parser::create_mosaic_parser("component A { Text { style: heading.small; } }")`
   returns `Parse error at 1:36: Expected SEMICOLON, got "."`. UI00's own `style: heading.small` example does not parse in
   the reference implementation. Go and Haskell carry the oldest ordering (`slot_type = KEYWORD | NAME | list_type`), TypeScript a third
   variant, and Python a hand-written table that is labelled "AUTO-GENERATED". Ruby and Elixir patch the order at runtime. Dart, Ruby and Elixir
   match the current source.
3. **No shared conformance corpus exists for any Mosaic front end, in any language (verified absent).** Each port has ad-hoc
   unit tests. Probing the same 5–8 inputs shows real behavioural divergence: nesting depth (Rust rejects past 170; Perl accepts 20,000;
   Python raises an uncaught `RecursionError` and Ruby a `SystemStackError` at ~3,000–5,000), error positions (Python and Ruby always report
   `1:1 Expected file`, while Rust and Perl give the real line and column), and the error model (Perl returns `(undef, $string)` and the others throw).
4. **8 of 30 lexer/parser packages are empty placeholders.** csharp, fsharp, java and kotlin `mosaic-lexer`/`mosaic-parser` each expose only
   `Ping()`, which returns the package name (5–11 LOC). The single test asserts that ping. The Kotlin README lists dependencies on grammar-tools, lexer and parser that
   the code does not have. Haskell is a real 18–31 LOC wrapper over the generic engine, but its only test is "description is non-empty".
   The wasm pair wraps the (stale) Rust crates and has only native-target smoke tests.
5. **Emitter correctness and injection gap (Python, measured).** A `.mosaic` string literal flows unescaped into generated code.
   The Python WebComponent emitter puts `${...}` and backticks into a JS template literal as-is, so generated code evaluates the expression at runtime.
   The Python React emitter puts raw `{`/`}` into JSX text, which produces broken JSX or evaluates expressions. The TypeScript React emitter does escape `{`/`}`
   (`react-renderer.ts:1025-1029`). Authors are trusted in this threat model, so this is a correctness and parity bug rather than a remote exploit.
6. **CI: only "CI gate" and "Human Languages Books gate" are required** (read with `gh api .../branches/main/protection`).
   Every Mosaic product workflow is path-filtered and **non-required**: visicalc, mosaicbook, journal-mosaic-web, deploy-mosaic-docs,
   release-task-app/journal/engram/visicalc/venture and deploy-*. Inside ci.yml, the Mosaic lanes are blocking through ci-gate. They are selected by
   **hand-maintained allowlists** in five `code/scripts/mosaic_*_ci_acceptance.py` files, whose comments record past misses. The required
   path never runs the web hosts after an emitter change: task-app and journal `host/web/BUILD` declare no dependency on any Mosaic compiler or emitter.
   `release-venture.yml` is tag-only and its last 4 runs (2026-08-31) all failed. Changes to `code/grammars/mosaic/**` trigger **no** package
   rebuilds: build-tool deliberately excludes `code/grammars/`, and only Ruby has a regen gate for it.
7. **Repo-rule compliance:** 141 Mosaic package or program directories (plus one loose JSON file under `code/packages/mosaic/`). BUILD/README/CHANGELOG are present everywhere except
   3 fixture-like program dirs. **79 have no `required_capabilities.json`.** That includes every `code/packages/mosaic/*` package, every Perl, Ruby, Elixir and TypeScript
   front-end port, 5 of 6 Go ports, 4 of 6 Rust `*-mosaic-app` crates and every `code/programs/mosaic/*` app. Python mosaic-lexer and mosaic-parser declare a
   **stale `fs:read`** of the grammar file, which they no longer read because the grammar is embedded (over-declared authority, rule 18). Monkey patching: **55 allowlisted hits in 20
   Mosaic files**. This matches the live inventory exactly; all entries are `tracked-follow-up`/`unfiled`.

---------------------------------------------------------------------------------------------------

## 1. Polyglot front-end ports (scope 1)

### 1.1 Inventory, sizes, generation method

LOC are tracked source and test lines (approximate test-case counts come from a regex over the test files). "Gen" means it embeds a grammar-tools table, "Hand" means a hand-written scanner or
recursive-descent parser, and "Stub" means a placeholder.

| Port | Method | src LOC | test LOC | ~tests | Biggest file |
|---|---|---|---|---|---|
| csharp/mosaic-lexer, -parser | **Stub** (`Ping()`) | 9 / 9 | 9 / 9 | 1 / 1 | MosaicLexer.cs 9 |
| fsharp/mosaic-lexer, -parser | **Stub** | 5 / 5 | 8 / 8 | 1 / 1 | 5 |
| java/mosaic-lexer, -parser | **Stub** (`ping()`) | 11 / 11 | 35 / 35 | 1 / 1 | 11 |
| kotlin/mosaic-lexer, -parser | **Stub** | 9 / 9 | 27 / 27 | 1 / 1 | 9 |
| wasm/mosaic-lexer, -parser | wasm-bindgen wrapper over Rust crate | 28 / 28 | inline 1 / 1 | 1 / 1 | lib.rs 28 |
| haskell/mosaic-lexer, -parser | Gen (Generated/*.hs) | 62 / 62 | 14 / 14 | 1 / 1 | TokenGrammar.hs 44 |
| dart/mosaic-lexer, -parser | Gen | 176 / 203 | 121 / 128 | 8 / 9 | _grammar.dart 166/183 |
| go/mosaic-lexer, -parser | Gen | 109 / 242 | 474 / 414 | 18 / 16 | grammar.go 176 |
| python/mosaic-lexer, -parser | "Gen" header but **parser table is hand-written** | 281 / 347 | 523 / 513 | 60 / 33 | _grammar.py 202 |
| typescript/mosaic-lexer, -parser | Gen | 310 / 423 | 497 / 453 | 73 / 52 | _grammar.ts 229 |
| ruby/mosaic_lexer, _parser | Gen + **runtime grammar rewrite** | 268 / 388 | 441 / 293 | 53 / 21 | _grammar.rb 206 |
| elixir/mosaic_lexer, _parser | Gen + **runtime grammar rewrite** | 302 / 408 | 449 / 335 | 43 / 26 | grammar.ex 207 |
| perl/mosaic-lexer, -parser | **Hand** | 337 / 486 | 252 / 222 | 78 / 41 | MosaicParser.pm 486 |
| swift/mosaic-lexer, -parser | **Hand** ("no grammar-tools dependency", MosaicLexer.swift:21) | 459 / 590 | 276 / 282 | 31 / 16 | MosaicParser.swift 558 |
| lua/mosaic_lexer, _parser | **Hand** (init.lua:66 "does NOT use grammar_tools") | 527 / 647 | 454 / 404 | 60 / 48 | init.lua 647 |

Analyzer, VM and emitters (go, perl, python, swift, typescript, elixir, lua, ruby) are hand-written everywhere, roughly 300–1,100 LOC each.
The biggest are typescript/mosaic-emit-react `react-renderer.ts` (1,115), typescript/mosaic-emit-webcomponent (1,105), go/mosaic-analyzer (934),
elixir/mosaic_emit_webcomponent (916) and lua/mosaic_emit_webcomponent (902). For reference, the Rust legacy path is mosaic-analyzer 1,049 LOC,
mosaic-vm 663 and mosaic-emit-react `lib.rs` 1,048 (its separate `pipeline.rs` for the MLL path is **14,032** LOC and has no polyglot counterpart).
Test counts per family are in §5.

Stub evidence:
- `code/packages/csharp/mosaic-lexer/MosaicLexer.cs:6-9`: `public string Ping() => "mosaic-lexer";` with the summary "Returns the package identifier used by the parity placeholder packages".
- `code/packages/java/mosaic-lexer/src/test/.../MosaicLexerTest.java`: the only case is `expect(new MosaicLexer().ping()).toEqual("mosaic-lexer")`.
- `code/packages/kotlin/mosaic-parser/README.md`: "Dependencies: grammar-tools, lexer, parser, mosaic-lexer". The code imports none of them.
- This is systemic: 52 csharp/fsharp/java/kotlin packages repo-wide contain "parity placeholder" text.

### 1.2 Grammar drift across "generated" ports (measured)

Method: I built `code/programs/rust/grammar-tools` (scratch target dir) and ran `compile-grammar`/`compile-tokens` on the current sources into the scratchpad.
I then compared rule order and rule line numbers. A line-number list identifies the source revision a table was compiled from.

Current `mosaic.grammar` rule lines: `20 30 48 67 69 73 75 86 88 90 107 111 122 124 131 144 156 170`.

| Port | Rule line numbers | `slot_type` order | `property_value` order (`enum_value` position) | Verdict |
|---|---|---|---|---|
| **rust/mosaic-parser** `_grammar.rs` | …111 **120 122 129 142 154 168** | list_type, KEYWORD, NAME | **after NAME (last)** | STALE; `diff` vs regenerated shows the enum_value move plus 6 line-number changes |
| go/mosaic-parser `grammar.go` | 20 **31** … **120…168** | **KEYWORD, NAME, list_type** | **last** | STALE (oldest). Comment at mosaic_parser.go claims "_grammar.go with list_type before KEYWORD", which is false |
| haskell/mosaic-parser | …120…168 | **KEYWORD, NAME, list_type** | **last** | STALE (oldest). Header embeds an absolute Windows developer path as "Source:" |
| typescript/mosaic-parser `_grammar.ts` | …**109 118 120 127 140 152 166** | **KEYWORD, NAME, list_type** | after KEYWORD, before NAME | STALE (third variant) |
| python/mosaic-parser `_grammar.py` | 9 12 30 50 58 … 155 (fabricated) | list_type first | 2nd; **DIMENSION before NUMBER** | **Hand-written** with `_gr/_tok/_rule` helpers, but its header says "AUTO-GENERATED — DO NOT EDIT" |
| dart / ruby / elixir | identical to current | list_type first | 2nd | current |

Token tables: Rust, Go, Dart, Ruby and Elixir match current line numbers. TypeScript orders NAME after the delimiters (harmless). Python's lexer table is from an older
`.tokens` revision (lines 20, 27, 28, …).

Ruby and Elixir carry **runtime grammar rewrites**: `ruby/mosaic_parser/.../parser.rb:93-147` (`fix_slot_type_ordering` and `fix_property_value_ordering`)
and `elixir/mosaic_parser/lib/coding_adventures/mosaic_parser.ex:111-142` (`fix_grammar_for_packrat`). They exist because the ordering bug bit
at least four ports independently. Their docs still quote the old grammar.

Impact (measured):
- Rust (scratch crate `rprobe`): `list<text>` parses OK, and **`style: heading.small;` fails** with `Parse error at 1:36: Expected SEMICOLON, got "."`.
  The Rust mosaic-parser tests contain **no** enum-value case (grep: 0 of 21 tests).
- Ordered-choice simulation in the Python engine (`probe_order.py`): with the Go/Haskell ordering, both `list<text>` slots and `heading.small` fail
  (`Parse error at 1:1`). Whether the Go, TS and Haskell engines recover by backtracking is engine-specific. Go's test suite does assert an `enum_value` node
  (`mosaic_parser_test.go:324-335`), which suggests the Go engine backtracks, but I could not run it (go 1.26 is required). TS has list tests (6) and an enum test (1). Haskell's only test is "description non-empty", so its behaviour is unverified.

Why nothing caught it: `ci.yml` job `mosaic-grammar-regen-check` (lines 2044-2097) covers **only** mosmodel, moslayout and mosstyle. Its comment says
"33 other committed _grammar.rs files currently differ from their sources … tracked in #14202". `ruby-grammar-regen-check` covers all Ruby
tables (paths `code/grammars/**` in `code/specs/data/ci-gates.json`), which is why Ruby is current. No Go, Python, TS, Dart, Haskell, Elixir or Rust
regen gate exists for `code/grammars/mosaic`. `code/scripts/_ts_grammar_compile.ts` exists, but nothing runs it as a check.

### 1.3 Does each port track the current language?

No. The "current Rust language" splits in two:
- **Legacy v1 `.mosaic`** (UI00): Rust `mosaic-lexer`, `mosaic-parser`, `mosaic-analyzer`, `mosaic-vm`, plus the legacy `lib.rs` paths of `mosaic-emit-react`, `-webcomponent`, `-html` and `-paint`,
  reached through `mosaic-compile`. The polyglot ports mirror this layer (with drift).
- **Current MIL/MLL/MSL** (UI13 mosmodel, UI14 moslayout, UI15 mosstyle, UI16 pipeline): Rust-only. Every product and every `code/packages/mosaic/*` package uses it,
  for example `layout Card { Column [ card-root ] { … Text ( content: slot: title ) } }` (`mosaic-pkg-card/src/Card.mll`). No polyglot port
  can lex or parse any `.mll`, `.mil` or `.msl` file (grep for mll/moslayout/mosstyle/mosmodel across non-Rust Mosaic ports: verified absent).

Even inside v1 the ports diverge on features. A crude grep for the primitive vocabulary in React emitters shows Rust handling `Grid`, while TS and Elixir lack
`Icon`/`Stack` and Swift lacks `Box`/`Text` literals. This is indicative only, because the grep is lexical.

Semantic checking is equally thin in Rust and Python (measured). `mosaic_analyzer::analyze` (Rust) accepts all of these: an undeclared `@nope`, `when` on a
`text` slot, `each` over a `bool`, unknown property `frobnicate`, and duplicate slot names. Python rejects undeclared slots and each-over-non-list only
later, in the **VM** (`MosaicVMError`). It also accepts when-on-text, unknown props and duplicate slots.

### 1.4 Shared conformance corpus and negative cases

**Verified absent** for the front end. `git ls-files | grep -iE 'mosaic.*(conformance|corpus|fixtures?|golden)'` hits only Rust app or emitter
conformance (mosaic-app-bindings/conformance, task-mosaic-app/conformance, emitter fixtures for Qt/XAML/Flutter/SwiftUI, Go mosaic-docs goldens). `code/grammars/mosaic/`
holds only the two grammar files, with no example corpus. `code/scripts/package_parity_report.py` is explicitly structural ("Directory presence is structural
evidence, not proof of API or behavioural parity"). The repo has the right pattern elsewhere: D18F/D18P/D18Q/D18T manifests run through all six
language packages, plus Unicode17 per-language conformance jobs. Mosaic does not use it.

Negative-case probe (same inputs, 4 implementations run):

| Input | Rust | Python | Ruby | Perl |
|---|---|---|---|---|
| `slot items: list<text>;` | OK | OK | OK | OK |
| `style: heading.small;` | **ERR 1:36** | OK | OK | OK |
| two root nodes | ERR 1:23 Expected RBRACE | ERR **1:1** "Expected file" | ERR **1:1** | ERR line 1 col 23 |
| unterminated `component A { Box {` | ERR 1:21 (long expected-set) | ERR **1:1** | ERR **1:1** | ERR col 21 |
| empty input | – | ERR 1:1 | – | ERR col 1 |
| nesting depth 2,000 | ERR "deeper than the supported limit (170)" | – | – | – |
| nesting 3,000 / 5,000 / 20,000 | – | **RecursionError** at 5,000 | **SystemStackError** at 3,000 | **accepts 20,000** (with "Deep recursion" warnings) |

Perl also leaks the absolute source path into error strings (`die` without a trailing newline: "… at /home/…/MosaicParser.pm line N"). It uses
package-level parse state `my ($tokens_ref, $pos)` (`MosaicParser.pm:74`), so it is not re-entrant.

Depth and size limits: Rust's engine enforces a rule-depth limit (`rust/parser/src/grammar_parser.rs:147,357`), and Go's compiled engine has `MaxDepth`
(`go/parser/compiled.go:86`). Whether `go/mosaic-parser`'s `NewGrammarParser` path uses it was not verified. No port declares an input-size limit. The hand-written
Perl, Swift and Lua parsers and the Python and Ruby engines have no depth guard (grep for max_depth/MAX_DEPTH/too deep in port sources returns only incidental hits).

### 1.5 Emitter output escaping (measured on Python; partial reading elsewhere)

`probe_emit.py`, source `Text { content: "x\"}); alert(1); //${`</script>`}"; }`:
- Python React: `<span>"x"}); alert(1); //${`</script>`}"</span>`. Raw `{`/`}` in JSX text are a syntax error or an evaluated expression. TS escapes
  `{`→`&#123;` and `}`→`&#125;` (`typescript/mosaic-emit-react/src/react-renderer.ts:1025-1029`), so the ports disagree.
- Python WebComponent: ``html += `<span>x"}); alert(1); //${`&lt;/script&gt;`}`;``. A literal `${…}` lands inside a JS template literal and is
  **evaluated** by the generated component. Backticks are not escaped either.
- Go React escapes only `\` and `'` for JS string attributes (`go/mosaic-emit-react/mosaic_emit_react.go:445-447`). Text is HTML-escaped (line 407).
Not verified for the other ports. A shared negative/escaping corpus would catch these directly.

### 1.6 Consumers

None outside the port families (verified by grep over code/programs, code/apps and non-Rust packages for each package or module name, excluding the ports'
own dirs, lockfiles and changelogs). Hits were only comments (`layout-to-paint/src/paint.ts`), generated-file banners ("Auto-generated by
mosaic-emit-react", which refers to the Rust crate), Rust-crate imports in `code/programs/typescript/visicalc/test/*.tsx`, and portfolio JSON. Intra-family edges exist
(TS mosaic-vm → analyzer → parser → lexer; TS `mosaic-ir-to-layout` → TS `mosaic-analyzer`), but nothing consumes the tops of those chains.
The wasm wrappers appear only in `code/sites/data/portfolio-packages.json` and the CI durations file.
**Conclusion: these are educational parity ports.**

### 1.7 Recommendation per family

| Family | Recommendation | Rationale |
|---|---|---|
| csharp/fsharp/java/kotlin `mosaic-lexer`/`-parser` (8 stubs) | **Retire, or mark as explicit placeholders excluded from parity counts.** If kept, the README must say "placeholder" and drop false dependency claims | Zero behaviour; inflates parity and portfolio stats; violates "every package must have extensive tests" in spirit |
| wasm `mosaic-lexer`/`-parser` | **Freeze**, then retire with the Rust v1 front end | Thin wrappers, no consumer, only native-target tests |
| Generated ports go/python/typescript/dart/haskell/ruby/elixir lexer+parser | **Keep only if bound to a shared corpus. Regenerate now.** Add a cross-language `mosaic` regen gate (extend `rust-grammar-regen-check`/ci-gates.json to `code/grammars/mosaic/**` for all lanes). Replace Python's hand table with real generator output. Delete the Ruby/Elixir runtime rewrites once their tables are current | Cheap to keep correct once generation is gated; good educational value for grammar-tools |
| Hand-written perl/swift/lua lexer+parser | **Keep as educational, bound to the corpus**, or freeze | They pass inputs the generated Rust fails, but differ on depth and error model |
| analyzer/vm/emit-react/emit-webcomponent × 8 languages (48 packages) | **Freeze and label "legacy v1 educational"**; do not invest in parity. If the owner wants polyglot Mosaic, port the **MIL/MLL/MSL** compilers instead, starting from a shared corpus | They model a language no product uses; emitter semantics diverge (escaping, primitives); ~25k LOC of maintenance surface |
| Rust v1 front end (`mosaic-lexer`/`-parser`/`-analyzer`/`-vm` + legacy emitter `lib.rs`) | Fix the stale table **or** formally deprecate v1 in UI00. Decide which before touching ports | It is the reference the ports are judged against, and it is currently wrong |

---------------------------------------------------------------------------------------------------

## 2. Mosaic CI and gates (scope 2)

### 2.1 What is required

`gh api repos/adhithyan15/coding-adventures/branches/main/protection/required_status_checks` returns contexts **["CI gate", "Human Languages Books gate"]**
(strict=false). The ruleset requires PRs (0 approvals) and linear history. Everything else is informational on PRs.

### 2.2 ci.yml (7,756 lines, 725 "mosaic" mentions)

Triggers: push, pull_request, schedule (full 15-shard Linux build every 6h; the 00:00 run also covers macOS and Windows) and workflow_dispatch. `continue-on-error`: **0 occurrences**.
`ci-gate` (line 7600) `needs:` every job below and accepts only `success|skipped`, so each Mosaic job is **blocking when selected**.

| Job | What it proves | Selected when | Blocking |
|---|---|---|---|
| `mosaic-grammar-regen-check` (2059) | Committed `_grammar.rs` of mosmodel/moslayout/mosstyle equals regenerated output | ci-gates.json paths `code/grammars/mos{model,layout,style}/**` and grammar-tools | yes |
| `ruby-grammar-regen-check` (2004) | Every Ruby `_grammar.rb` (incl. mosaic_lexer/_parser) equals regenerated output | `code/grammars/**` | yes; the **only** gate on `code/grammars/mosaic` |
| `mosaic-flutter-platform-library` (2421) | Flutter platform library builds per OS | detect output | yes |
| `mosaic-linux-runtime` (2946–4476, ~1,500 lines) | Rust engine round-trips through Qt, Flutter and Compose bindings; builds Trestle, Journal and Engram for Android (Compose and Flutter); launches them on an Android emulator | `needs_mosaic_{qt,flutter,compose}_runtime` | yes |
| `build` matrix steps | Swift runtime round-trip, Flutter iOS build, TaskApp WinUI shell, XAML binding round-trip, Venture Windows/macOS acceptance, plus every affected package's BUILD | build-tool affected set + detect flags | yes |
| `forme-*`, d18*, unicode17-* | not Mosaic | – | – |

Selection scripts (`code/scripts/mosaic_{xaml_windows,swift_runtime,qt_runtime,flutter_runtime,compose_runtime}_ci_acceptance.py`, 106–138 LOC each)
compare the build plan's `affected_packages` (transitive) with a **hand-maintained `ACCEPTANCE_PACKAGES` frozenset** (13–18 entries) plus the prefix
`mosaic/mosaic-pkg-`. Their comments document misses that a derived rule would have avoided, for example in `mosaic_swift_runtime_ci_acceptance.py`:
"This lane has built and launched Engram since #13728 without Engram being able to trigger it". Lists are inconsistent: Flutter lists
`mosaic/programs/engram-app` but not `rust/engram-mosaic-app`, and XAML lists only task-app. Because `rust/mosaic-compile` depends on **every** emitter
(Cargo.toml) and is in all five lists, **any** emitter change triggers all five native lanes. That over-triggers native lanes while still missing web.

### 2.3 Build-tool handling (code/programs/go/build-tool)

- `main.go:2335`: language `mosaic` maps to the `rust` toolchain (Mosaic packages are tested by a Cargo smoke harness).
- `repository_inputs.go:12-120, 2161, 4972-4990`: any `.mil/.mll/.msl/mosaic-package.toml` under `code/` triggers `rust/mosaic-package-resolver` (added after a
  CI-green miss described in the comment).
- `main.go:2372-2375` and `detect_languages_test.go:52-70`: `code/grammars/` is **deliberately not shared**, and no repository-input rule maps `code/grammars/mosaic/*`
  to any package (only vos/pif/warrant/rust grammars are mapped). **An edit to `mosaic.grammar` or `mosaic.tokens` rebuilds none of the ~30 front-end ports
  and triggers only the Ruby regen gate** (by reading; not executed).
- Products do not depend on emitters through Cargo. `code/programs/mosaic/{engram,journal,photo-picker,venture}-app/Cargo.toml` dev-depend on the compilers,
  artifact-builder, manifest, resolver and app-runtime, but **not** on `mosaic-compile` or any `mosaic-emit-*`. Exceptions: task-app depends on `mosaic-emit-paint`, and
  `visicalc/BUILD` declares `# build-tool: deps=rust/mosaic-compile rust/spreadsheet-wasm`.
  The web hosts `task-app/host/web/BUILD`, `task-app/host/web/webcomponent/BUILD` and `journal-app/host/web/BUILD` contain **no** Mosaic dependency
  (grep "mosaic|build-tool": 0 hits), so they run against committed or regenerated outputs without being retriggered by an emitter change.
  **Net: in the required path, a change to `mosaic-emit-react`, `-html` or `-webcomponent` rebuilds `mosaic-compile` and the five native lanes, but re-runs no web
  product host. Web coverage lives only in the non-required workflows below.**
- Hygiene: `code/programs/go/build-tool/build-tool.exe` is a **tracked binary** (`git ls-files` confirms).

### 2.4 Standalone workflows (all non-required)

| Workflow | Triggers | Proves | Recent health (`gh run list`, last ~12) |
|---|---|---|---|
| visicalc.yml | PR + push (paths incl. `rust/mosaic-*/**`, compilers, mosaic-pkg-grid) + dispatch | HTML/WebComponent typography, root Mosaic package check, visicalc-mosaic-app tests, WASM lifecycle, regenerate controls + npm test, Flutter/XAML typography | green (2 push runs cancelled) |
| mosaicbook.yml | PR + push (`code/packages/mosaic/**`, `rust/mosaic-*/**`) | build mosaic-compile, Go mosaicbook checker tests, compile the story catalogue | green |
| journal-mosaic-web.yml | PR + push | journal-mosaic-app native tests, wasm via the Mosaic loader, regenerate JournalApp + npm test, prod build | green |
| deploy-mosaic-docs.yml | PR + push (all emitters + compilers + pkgs) | golden snapshots for 9 gallery panes, site generation, non-empty check; deploy on push | green |
| release-task-app.yml | PR (22 paths incl. `rust/mosaic-emit-*/**`; **not** compilers or `packages/mosaic/**`) + dispatch | validate, build web and native, publish | 1 failure on 12-17, else green |
| release-journal.yml | PR (react/qt/compose emitters only) + dispatch | validate, build web (npm test) and native | green |
| release-engram.yml | PR (only react/xaml emitters; app-bindings **templates** only) + dispatch. Builds compose/swiftui/flutter/qt/xaml, but changes to those emitters do not trigger it | 1 `continue-on-error` | intermittent failures 12-07, 12-13, 12-15 |
| release-visicalc.yml | PR (emit-react, visicalc paths) + tag push + dispatch | web build, checksums, draft release | green |
| **release-venture.yml** | **tag push only** (`venture-v*`) | portable packages, all backends, platform bridges | **last 4 runs 2026-08-31 all failure**; never re-verified |
| deploy-{task-app,journal,engram}.yml | push to main only | build and deploy web | mostly green (journal 1 failure 11-01) |
| deploy-visicalc.yml | PR + push | build and deploy | green |

Scheduled full CI (`ci.yml` schedule): 9 of the last 11 failed or were cancelled. In the newest failing run (50680408925), Mosaic jobs were green
(`mosaic_grammar_regen=success`, `mosaic_flutter_platform_library=success`, `mosaic_linux_runtime=success`). The only failure was `python/content_addressable_storage`
(668/669 built). I did not mine older runs for Mosaic failures.

---------------------------------------------------------------------------------------------------

## 3. Repo-rule compliance sweep (scope 3)

Enumeration: every tracked directory matching `mosaic*`, `mos*-*`, `*-mosaic-app` or `Mosaic.Flux` under code/packages and code/programs, plus every child of
`code/packages/mosaic` and `code/programs/mosaic` (mosfet excluded). The result is 142 entries: 141 directories and one loose JSON file.
Columns: BUILD, README.md, CHANGELOG (`md` or sharded `d`), capability manifest (`std/v1` = repo schema URL, version 1), declared capability categories.

Findings:
- **Docs:** all present except `code/programs/mosaic/{hello-dialog-xaml,toolkit-multi-demo,toolkit-xaml-showcase}` (fixture-like dirs of .mil/.mll/.msl with no
  BUILD/README/CHANGELOG; they are build-graph orphans) and `code/packages/mosaic/mosaicbook-degradations.json` (a loose file, not a package).
- **Capability manifests: 62 present (all `std/v1`), 79 absent** (the JSON file is excluded). Missing: all 30 `code/packages/mosaic/*`; cpp/csharp/dart/kotlin/swift/typescript
  `mosaic-flux-*`; all elixir (6), perl (6), ruby (6) and typescript front-end (6) ports; go analyzer/emitters/parser/vm (5 of 6); haskell lexer and parser;
  rust `engram-`, `photo-picker-`, `task-` and `visicalc-mosaic-app` (journal and spice have one); every `code/programs/mosaic/*`, go `mosaic-docs` and `mosaicbook-server`,
  and rust `programs/mosaic-dev`. No repo script enforces manifest presence (searched code/scripts and build-tool). Go generates
  `gen_capabilities.go` for 106 of 558 manifests, and go/mosaic-lexer is not among them.
- **Over-declared authority:** `python/mosaic-lexer` and `python/mosaic-parser` declare `fs:read ../../grammars/mosaic/mosaic.{tokens,grammar}` with the
  justification "Reads token grammar definition file … at initialization". The code imports the embedded `_grammar.py` and opens no file
  (grep for open/Path/read_text: none). This violates rule 18 (smallest authority), and the manifest is stale.
- Ruby `tokenizer.rb:50` and `parser.rb:41` still compute `GRAMMAR_DIR` from the repo layout (now unused). `load_parser_grammar(COMPILED_GRAMMAR_PATH)` loads the
  compiled `.rb` from a path at runtime through a mutex-cached loader. This is host-path-coupled, but the file is the package's own source.
- Rust library crates with fs authority (out of my port scope, flagged for the Rust auditors): `mosaic-package-resolver` (fs:list, fs:read), `mosaic-package-manifest` (fs:read),
  `mosaic-package-artifact-builder` (fs create/delete/list/read/write) and **`moslayout-compiler` (fs:read, fs:write, proc:exec, stdout:write)**.
- **Exported mutable globals:** Go `var TokenGrammarData = &gt.TokenGrammar{…}` (`go/mosaic-lexer/grammar_data.go:14`) and `var ParserGrammarData`
  (`go/mosaic-parser/grammar.go:21`) are exported pointers that any importer can mutate process-wide (rule 20: "Owners freeze or seal what they export").
  Perl parser uses package-level `($tokens_ref, $pos)`.
- **Monkey patching (CI-S16):** `code/specs/data/monkey-patching/allowlist.json` has **55 hits across 20 Mosaic files**, all
  `tracked-follow-up`, reference `unfiled`. A live `monkey_patch_policy.py inventory` gives the same 55. Breakdown: TS flux middleware tests JS3 ×10 each
  (html and webcomponent); task-app web tests JS3 ×10 and JS2 ×3; `mosaic-app-bindings` XAML driver CS1 ×5 and Swift driver SW1 ×1; venture-browser JS2 ×4;
  visicalc release spec JS2 ×2; engram host JS2 ×1 (**production code**, `engram-app/host/web/engram-host.mjs`); task-app `host/web/src/webcomponent.ts` JS2 ×1
  (**production code**); scripts tests PY2/PY3 ×5; `perl/mosaic-vm/t/01-basic.t` PL1 ×1. The Perl hit is
  `*{"BadRenderer::$m"} = sub {}` into a package the test itself defines, so it is arguably a false positive. The policy's own documented limits
  ("Lexical outside Python … Not seen is not clean") mean the Lua, Elixir and Haskell ports are not proven clean.
- Full per-package compliance table: appendix A.

---------------------------------------------------------------------------------------------------

## 4. Evidence-ladder status (VER00 §3) for the polyglot ports

- E1 unit tests: present in most ports (counts in §5); stubs have 1 trivial test each.
- Property tests: **verified absent** (grep hypothesis/fast-check/proptest/QuickCheck/StreamData/PBT across all non-Rust Mosaic packages: 0 hits).
- Fuzz: verified absent. `.warrant` files: verified absent (no `*.warrant` under any Mosaic path).
- Coverage config: Python pyprojects configure coverage, and TS `npm test` uses `--test-coverage-lines=80`. Others were not checked individually.
- Shared conformance corpus: absent (§1.4). Golden or snapshot tests: none for the polyglot ports (Rust emitters have fixtures).
- Spec: UI00 covers v1 and the ports. No spec names the ports' status (legacy or educational), and none defines a cross-language AST or IR schema. Each analyzer defines its own IR shape.

---------------------------------------------------------------------------------------------------

## 5. Per-package scorecard (polyglot scope)

tests = approximate test cases; prop/fuzz = property/fuzz tests; caps = capability manifest; host = host-API violations in library code (by reading); LOC = biggest source file.

| Package(s) | tests | prop | fuzz | caps | host | LOC | Notable risk |
|---|---|---|---|---|---|---|---|
| csharp/fsharp/java/kotlin lexer+parser (8) | 1 each (kotlin ~1) | – | – | yes (empty) | none | ≤11 | **stub**; misleading README/deps |
| wasm lexer+parser | 1 native each | – | – | yes | none | 28 | wraps stale Rust table |
| haskell lexer+parser | 1 each | – | – | **no** | none | 44 | stale grammar order; 1 trivial test |
| dart lexer+parser | 8 / 9 | – | – | yes | none | 183 | current grammar, no regen gate |
| go lexer / parser | 18 / 16 | – | – | yes / **no** | none | 176 | **stale grammar**; exported mutable grammar vars |
| python lexer / parser | 60 / 33 | – | – | yes (**stale fs:read**) | none | 202 | hand table labelled generated; RecursionError; 1:1 errors |
| typescript lexer / parser | 73 / 52 | – | – | **no** | none | 229 | stale (3rd variant) |
| ruby lexer / parser | 53 / 21 | – | – | **no** | path-coupled loader | 206 | runtime grammar rewrite; SystemStackError; 1:1 errors |
| elixir lexer / parser | 43 / 26 | – | – | **no** | none | 207 | runtime grammar rewrite |
| perl lexer / parser | 78 / 41 | – | – | **no** | none | 486 | no depth limit; global parse state; path in errors |
| swift lexer / parser | 31 / 16 | – | – | yes | none | 558 | hand-written; not executed |
| lua lexer / parser | 60 / 48 | – | – | yes | none | 647 | hand-written; not executed |
| go analyzer/vm/emit-react/emit-wc | 17/12/11/12 | – | – | **no** | none | 934 | JS escaping only `\` and `'` |
| python analyzer/vm/emit-react/emit-wc | 52/27/35/75 | – | – | yes | none | 688 | **template-literal and JSX injection (measured)** |
| typescript analyzer/vm/emit-react/emit-wc/ir-to-layout | 64/40/132/104/88 | – | – | **no** (ir-to-layout yes) | none | 1,115 | largest emitters; orphaned chain |
| ruby analyzer/vm/emitters | 35/14/23/34 | – | – | **no** | none | 498 | – |
| elixir analyzer/vm/emitters | 48/28/100/102 | – | – | **no** | none | 916 | – |
| lua analyzer/vm/emitters | 54/38/45/46 | – | – | yes | none | 902 | – |
| perl analyzer/vm/emitters | 71/46/31/34 | – | – | **no** | none | 577 | PL1 hit in vm test |
| swift analyzer/vm/emitters | 19/13/11/12 | – | – | yes | none | 485 | – |

---------------------------------------------------------------------------------------------------

## 6. Proposed building-block decomposition (this scope)

Goal: small blocks with explicit contracts, verified leaf first, where each language port earns its keep only by passing the shared corpus.

**B0 Grammar source of truth** (`code/grammars/mosaic/*`, later `moslayout`/`mosmodel`/`mosstyle`).
Contract: versioned `.tokens`/`.grammar` plus `code/grammars/mosaic/corpus/{accept,reject}/*.mosaic`, each with an expected token stream, a canonical AST JSON and,
for rejects, the expected `{code, line, col}`. Gate: grammar-tools validate, plus "every generated table in every lane equals regen" (one job, all lanes, paths
`code/grammars/mosaic/**`). The build-tool gets a repository-input rule mapping `code/grammars/mosaic/**` to every `*/mosaic[-_]{lexer,parser}`.

**B1 Lexer** (per language). Contract: `tokenize(source, limits) -> Result<[Token{type,value,line,col}], LexError{code,line,col}>`; max input bytes; no host
I/O; deterministic. Verify: the corpus token streams, plus PBT (any input either errors or round-trips token spans), plus fuzz in Rust.

**B2 Parser** (per language). Contract: `parse(tokens, limits{max_depth, max_nodes}) -> Result<AST, ParseError{code,line,col,expected[]}>` with canonical AST JSON
for corpus diffing. Shared limits equal Rust's (depth 170 or whatever is chosen). Verify: accept/reject corpus, including the depth-bomb, unterminated, two-root,
`list<…>`, enum-value and keyword-as-property cases; error positions must match.

**B3 Analyzer** (IR builder). Contract: AST → typed IR (JSON Schema shared across languages) plus typed diagnostics. The semantic rules missing today (undeclared slot,
`when` needs bool, `each` needs list, duplicate slot, unknown property per primitive) move **here** from the VM. Verify: IR snapshots plus a diagnostic corpus.

**B4 VM/traversal**. Contract: IR → renderer callbacks, with no validation responsibilities. Verify: callback-trace snapshots.

**B5 Escaping primitives** (new, tiny, shared spec): `js_string`, `jsx_text`, `template_literal`, `html_text`, `html_attr`, `css_value`. Contract tables with
adversarial vectors (`${`, backtick, `</script>`, `{}`, quotes, newline, U+2028). Verify each language against the same vector file. This is the block that
fixes §1.5.

**B6 Emitters** (React, WebComponent). They are composed only from B4 and B5. Verify: golden output per corpus component plus "generated code parses" (tsc/esbuild in a
sandbox) as E2.

**B7 Product binding** (Rust only): mosaic-compile → product host. Contract: declared build-graph edges (`# build-tool: deps=` or Cargo) from each
web host to the emitters it consumes, replacing hand-written `ACCEPTANCE_PACKAGES` lists with a derived reverse-dependency query.

Verification order: B0 → B1 (Rust, then generated lanes, then hand lanes) → B2 → B5 → B3 → B4 → B6 → B7. Retire or freeze any language
that has not reached B2 green on the corpus. Do the same in the MLL/MIL/MSL family before considering any new polyglot ports.

---------------------------------------------------------------------------------------------------

## Appendix A: compliance table (BUILD | README | CHANGELOG | caps manifest | declared capabilities)

| package | BUILD | README | CHANGELOG | caps | categories |
|---|---|---|---|---|---|
| cpp/mosaic-flux-qt | Y | Y | md | - | - |
| csharp/Mosaic.Flux | Y | Y | md | - | - |
| csharp/mosaic-lexer | Y | Y | md | std/v1 | none |
| csharp/mosaic-parser | Y | Y | md | std/v1 | none |
| dart/mosaic-flux-flutter | Y | Y | md | - | - |
| dart/mosaic-lexer | Y | Y | md | std/v1 | none |
| dart/mosaic-parser | Y | Y | md | std/v1 | none |
| elixir/mosaic_analyzer | Y | Y | md | - | - |
| elixir/mosaic_emit_react | Y | Y | md | - | - |
| elixir/mosaic_emit_webcomponent | Y | Y | md | - | - |
| elixir/mosaic_lexer | Y | Y | md | - | - |
| elixir/mosaic_parser | Y | Y | md | - | - |
| elixir/mosaic_vm | Y | Y | md | - | - |
| fsharp/mosaic-lexer | Y | Y | md | std/v1 | none |
| fsharp/mosaic-parser | Y | Y | md | std/v1 | none |
| go/mosaic-analyzer | Y | Y | md | - | - |
| go/mosaic-emit-react | Y | Y | md | - | - |
| go/mosaic-emit-webcomponent | Y | Y | md | - | - |
| go/mosaic-lexer | Y | Y | md | std/v1 | none |
| go/mosaic-parser | Y | Y | md | - | - |
| go/mosaic-vm | Y | Y | md | - | - |
| haskell/mosaic-lexer | Y | Y | md | - | - |
| haskell/mosaic-parser | Y | Y | md | - | - |
| java/mosaic-lexer | Y | Y | md | std/v1 | none |
| java/mosaic-parser | Y | Y | md | std/v1 | none |
| kotlin/mosaic-flux-compose | Y | Y | md | - | - |
| kotlin/mosaic-lexer | Y | Y | md | std/v1 | none |
| kotlin/mosaic-parser | Y | Y | md | std/v1 | none |
| lua/mosaic_analyzer | Y | Y | md | std/v1 | none |
| lua/mosaic_emit_react | Y | Y | md | std/v1 | none |
| lua/mosaic_emit_webcomponent | Y | Y | md | std/v1 | none |
| lua/mosaic_lexer | Y | Y | md | std/v1 | none |
| lua/mosaic_parser | Y | Y | md | std/v1 | none |
| lua/mosaic_vm | Y | Y | md | std/v1 | none |
| mosaic/mosaic-pkg-calendar | Y | Y | md | - | - |
| mosaic/mosaic-pkg-card | Y | Y | md | - | - |
| mosaic/mosaic-pkg-card-browser | Y | Y | md | - | - |
| mosaic/mosaic-pkg-checklist | Y | Y | md | - | - |
| mosaic/mosaic-pkg-collection-actions | Y | Y | md | - | - |
| mosaic/mosaic-pkg-deck-options | Y | Y | md | - | - |
| mosaic/mosaic-pkg-deck-stats | Y | Y | md | - | - |
| mosaic/mosaic-pkg-dialog | Y | Y | md | - | - |
| mosaic/mosaic-pkg-draft-editor | Y | Y | md | - | - |
| mosaic/mosaic-pkg-grid | Y | Y | md | - | - |
| mosaic/mosaic-pkg-note-editor | Y | Y | md | - | - |
| mosaic/mosaic-pkg-note-type-editor | Y | Y | md | - | - |
| mosaic/mosaic-pkg-notes | Y | Y | md | - | - |
| mosaic/mosaic-pkg-project-nav | Y | Y | md | - | - |
| mosaic/mosaic-pkg-rating-controls | Y | Y | md | - | - |
| mosaic/mosaic-pkg-review-actions | Y | Y | md | - | - |
| mosaic/mosaic-pkg-review-card | Y | Y | md | - | - |
| mosaic/mosaic-pkg-review-history | Y | Y | md | - | - |
| mosaic/mosaic-pkg-session-progress | Y | Y | md | - | - |
| mosaic/mosaic-pkg-sheet | Y | Y | md | - | - |
| mosaic/mosaic-pkg-spice-workbench | Y | Y | md | - | - |
| mosaic/mosaic-pkg-toolkit | Y | Y | md | - | - |
| mosaic/mosaic-std-controls | Y | Y | md | - | - |
| mosaic/mosaic-std-foundation | Y | Y | md | - | - |
| mosaic/mosaicbook-degradations.json | N | N | - | - | - |
| perl/mosaic-analyzer | Y | Y | md | - | - |
| perl/mosaic-emit-react | Y | Y | md | - | - |
| perl/mosaic-emit-webcomponent | Y | Y | md | - | - |
| perl/mosaic-lexer | Y | Y | md | - | - |
| perl/mosaic-parser | Y | Y | md | - | - |
| perl/mosaic-vm | Y | Y | md | - | - |
| python/mosaic-analyzer | Y | Y | md | std/v1 | none |
| python/mosaic-emit-react | Y | Y | md | std/v1 | none |
| python/mosaic-emit-webcomponent | Y | Y | md | std/v1 | none |
| python/mosaic-lexer | Y | Y | md | std/v1 | fs:read |
| python/mosaic-parser | Y | Y | md | std/v1 | fs:read |
| python/mosaic-vm | Y | Y | md | std/v1 | none |
| ruby/mosaic_analyzer | Y | Y | md | - | - |
| ruby/mosaic_emit_react | Y | Y | md | - | - |
| ruby/mosaic_emit_webcomponent | Y | Y | md | - | - |
| ruby/mosaic_lexer | Y | Y | md | - | - |
| ruby/mosaic_parser | Y | Y | md | - | - |
| ruby/mosaic_vm | Y | Y | md | - | - |
| rust/engram-mosaic-app | Y | Y | md | - | - |
| rust/journal-mosaic-app | Y | Y | md | std/v1 | none |
| rust/mosaic-analyzer | Y | Y | md | std/v1 | none |
| rust/mosaic-app-bindings | Y | Y | d | std/v1 | none |
| rust/mosaic-app-capi | Y | Y | md | std/v1 | none |
| rust/mosaic-app-conformance | Y | Y | md | std/v1 | none |
| rust/mosaic-app-runtime | Y | Y | md | std/v1 | none |
| rust/mosaic-app-wasm | Y | Y | md | std/v1 | none |
| rust/mosaic-compile | Y | Y | md | std/v1 | env:read;fs:create;fs:list;fs:read;fs:write;proc:signal;stdout:write |
| rust/mosaic-driver | Y | Y | md | std/v1 | env:read;fs:read;proc:signal;stdout:write |
| rust/mosaic-emit-compose | Y | Y | d | std/v1 | none |
| rust/mosaic-emit-flutter | Y | Y | d | std/v1 | none |
| rust/mosaic-emit-html | Y | Y | d | std/v1 | none |
| rust/mosaic-emit-paint | Y | Y | md | std/v1 | none |
| rust/mosaic-emit-qt | Y | Y | md | std/v1 | none |
| rust/mosaic-emit-react | Y | Y | md | std/v1 | none |
| rust/mosaic-emit-swiftui | Y | Y | d | std/v1 | none |
| rust/mosaic-emit-webcomponent | Y | Y | md | std/v1 | none |
| rust/mosaic-emit-xaml | Y | Y | d | std/v1 | none |
| rust/mosaic-ios-project | Y | Y | md | std/v1 | none |
| rust/mosaic-lexer | Y | Y | md | std/v1 | none |
| rust/mosaic-microbenchmark | Y | Y | md | std/v1 | env:read;fs:create;fs:read;fs:write;stdout:write;time:read |
| rust/mosaic-package-artifact-builder | Y | Y | d | std/v1 | fs:create;fs:delete;fs:list;fs:read;fs:write |
| rust/mosaic-package-manifest | Y | Y | md | std/v1 | fs:read |
| rust/mosaic-package-resolver | Y | Y | md | std/v1 | fs:list;fs:read |
| rust/mosaic-parser | Y | Y | md | std/v1 | none |
| rust/mosaic-vm | Y | Y | md | std/v1 | none |
| rust/moslayout-compiler | Y | Y | md | std/v1 | fs:read;fs:write;proc:exec;stdout:write |
| rust/mosmodel-compiler | Y | Y | md | std/v1 | none |
| rust/mosstyle-compiler | Y | Y | md | std/v1 | none |
| rust/photo-picker-mosaic-app | Y | Y | md | - | - |
| rust/spice-mosaic-app | Y | Y | md | std/v1 | none |
| rust/task-mosaic-app | Y | Y | md | - | - |
| rust/visicalc-mosaic-app | Y | Y | md | - | - |
| swift/mosaic-analyzer | Y | Y | d | std/v1 | none |
| swift/mosaic-emit-react | Y | Y | d | std/v1 | none |
| swift/mosaic-emit-webcomponent | Y | Y | d | std/v1 | none |
| swift/mosaic-flux-swiftui | Y | Y | md | - | - |
| swift/mosaic-lexer | Y | Y | d | std/v1 | none |
| swift/mosaic-parser | Y | Y | d | std/v1 | none |
| swift/mosaic-vm | Y | Y | d | std/v1 | none |
| typescript/mosaic-analyzer | Y | Y | md | - | - |
| typescript/mosaic-emit-react | Y | Y | md | - | - |
| typescript/mosaic-emit-webcomponent | Y | Y | md | - | - |
| typescript/mosaic-flux-html | Y | Y | md | - | - |
| typescript/mosaic-flux-react | Y | Y | md | - | - |
| typescript/mosaic-flux-webcomponent | Y | Y | md | - | - |
| typescript/mosaic-ir-to-layout | Y | Y | md | std/v1 | none |
| typescript/mosaic-lexer | Y | Y | md | - | - |
| typescript/mosaic-parser | Y | Y | md | - | - |
| typescript/mosaic-vm | Y | Y | md | - | - |
| wasm/mosaic-lexer | Y | Y | md | std/v1 | none |
| wasm/mosaic-parser | Y | Y | md | std/v1 | none |
| prog:go/mosaic-docs | Y | Y | md | - | - |
| prog:go/mosaicbook-server | Y | Y | md | - | - |
| prog:mosaic/engram-app | Y | Y | d | - | - |
| prog:mosaic/hello-dialog-xaml | N | N | - | - | - |
| prog:mosaic/journal-app | Y | Y | d | - | - |
| prog:mosaic/photo-picker-app | Y | Y | md | - | - |
| prog:mosaic/task-app | Y | Y | md | - | - |
| prog:mosaic/toolkit-multi-demo | N | N | - | - | - |
| prog:mosaic/toolkit-xaml-showcase | N | N | - | - | - |
| prog:mosaic/venture-browser | Y | Y | md | - | - |
| prog:mosaic/visicalc | Y | Y | md | - | - |
| prog:rust/mosaic-dev | Y | Y | md | - | - |
