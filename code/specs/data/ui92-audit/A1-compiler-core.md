# A1 — Mosaic compiler core (front end, packages, style): VER audit

Auditor scope: `code/grammars/{mosaic,mosmodel,moslayout,mosstyle}`, Rust crates
`mosaic-lexer`, `mosaic-parser`, `mosaic-analyzer`, `mosaic-vm`,
`mosmodel-compiler` (.mil), `moslayout-compiler` (.mll), `mosstyle-compiler`
(.msl), `mosaic-package-manifest`, `mosaic-package-resolver`,
`mosaic-package-artifact-builder`, `mosaic-compile`, `mosaic-driver`,
`mosaic-microbenchmark`, and the program `code/programs/rust/mosaic-dev`.
(There is exactly one `mosstyle-*` crate: `mosstyle-compiler`. `mosmodel-compiler`
and `moslayout-compiler` are the Mosaic-specific IR/layout crates the task asked
to include.) Emitters, `mosaic-app-*`, `mosaic-ios-project` are other auditors'
scope and are only discussed where the core depends on them.

Repo state: HEAD `aade1bf9c6` (2026-12-21), shallow clone (52 commits), working
tree left clean (`git status --porcelain` = 0 lines after the audit). All builds
used `CARGO_TARGET_DIR` under the scratchpad and `--locked`.

Probe harness (not in repo): `/tmp/claude-0/s/343238912769/scratchpad/a1/probe/src/main.rs`
(hostile-input probes + a 20k-iteration mutation fuzzer per entry point);
capability-analyzer outputs in `/tmp/claude-0/s/343238912769/scratchpad/a1/cap-*.txt`;
regenerated grammars in `/tmp/claude-0/s/343238912769/scratchpad/a1/regen/`.

---------------------------------------------------------------------------

## 0. Executive summary (ranked)

| # | Sev | Finding | Evidence |
|---|-----|---------|----------|
| 1 | **High** | **Hostile dependency package aborts the compiler (stack overflow).** Per-file parse depth is capped, but the resolver inlines `pkg::P::C` trees with no bound on *composed* depth. 201 tiny components each nesting 40 `Column`s (each file individually legal) → `thread 'main' has overflowed its stack / fatal runtime error: stack overflow, aborting` inside `LayoutPackageResolver::resolve` (release build, 8 MiB main stack). n=50 (depth ~2,040) passes in 155 ms; n=200 (depth ~8,040) aborts. | probe `chain` mode; §6.3 |
| 2 | **High** | **Exponential expansion from a hostile dependency.** No node budget in inlining: a chain of n components where each mounts the next twice yields 2^(n+1)−1 nodes. n=20 (21 files of ~60 bytes) → 2,097,151 nodes, 50.3 s; n=18 → 524,287 nodes, 12.2 s; +2 levels ≈ ×4 time. n≈30 would exhaust memory. | probe `diamond` mode; §6.3 |
| 3 | **High** | **Legacy `.mosaic` front end panics on any malformed input although its API returns `Result`.** `mosaic_analyzer::analyze(source) -> Result<_, AnalyzeError>` calls `mosaic_parser::parse`, which does `panic!("Mosaic parse failed: …")` (`mosaic-parser/src/lib.rs:134-136`), and `mosaic_lexer::tokenize` panics likewise (`mosaic-lexer/src/lib.rs:97-101`). `analyze("")`, `analyze("$")`, `analyze("component {")` all panic. Mutation fuzz: 18,298 panics / 20,000 inputs. The position info (`1:11`) the parser computed is lost inside the panic. | probe `analyzer`, `fuzz-mosaic` |
| 4 | **High** | **Committed Rust `_grammar.rs` for the legacy `.mosaic` parser has drifted from `code/grammars/mosaic/mosaic.grammar`, and CI does not check it.** Regenerating with `grammar-tools compile-grammar` moves `enum_value` from last to second alternative of `property_value` (the grammar's own comment says ordering matters). Effect, verified: `analyze("component L { Column { align: center.x; } }")` → panic `Expected SEMICOLON, got "."`, although UI00 §grammar defines `enum_value = IDENT DOT IDENT`. CI's `mosaic-grammar-regen-check` (`.github/workflows/ci.yml:2059-2097`) regenerates only `mosmodel moslayout mosstyle`; `rust-grammar-regen-check` covers other languages. The three live grammars regenerate byte-identical (0 diff lines). | §1.2 |
| 5 | **High** | **Capability manifests landed in #21992/#21995/#22002 (2026-12-20) fail the repo's own Rust capability analyzer (VER08a) in 9 of 13 crates + `mosaic-dev` (no manifest).** The manifests deliberately omit test-only I/O ("Tests-only I/O … is not declared") but VER08a line 68 says `#[cfg(test)]` modules are analysed as ordinary code. Four crates also hit CAP003 (unanalysable `macro_rules!`/`include` constructs) which "no exception can waive". No CI job runs `ca-capability-analyzer-rs` on these crates (grep of `.github/workflows/*.yml`: 0 hits). Production-code claims are accurate by hand-reading. | §5 |
| 6 | **High** (architecture) | **Library crates own ambient filesystem authority with `"target": "*"`** (`mosaic-package-manifest`, `-resolver`, `-artifact-builder`: 0/67/… direct `std::fs` calls) instead of accepting injected narrow capabilities (CLAUDE.md rules 16-18, VER00 §8.6.4). The builder even keeps three `thread_local!` registries (`WRITTEN_THIS_BUILD`, `WRITTEN_KEYS_THIS_BUILD`, `PROTECTED_EXPORT_FILES`, `lib.rs:11153-11236`) because it has no injected output sink. Default search paths walk **every ancestor of the package root to `/`** adding each `packages/` and `packages/mosaic/` (`default_package_search_paths`, `lib.rs:10605-10620`), and `scan_for_package` takes the first `read_dir` hit whose manifest name matches (OS-unspecified order; `AmbiguousPackage` from publishing-v1 Phase 1b is still unbuilt — 0 occurrences). | §5, §6.3 |
| 7 | **High** (cohesion) | **`mosaic-package-artifact-builder` is a 25,922-line single `lib.rs`** (11,460 production + 14,462 test lines, 203 production fns, 355 in-file tests). It mixes ~13 responsibilities; ~5,000+ lines are per-platform project scaffolding (Android/Compose 2,248, Flutter 1,061, iOS 719, Qt 639, XAML 368, web 445, plus the 882-line `emit_project_shell`). It reaches into **81 distinct emitter-internal symbols** and 30 `mosaic_app_bindings`/`mosaic_ios_project` symbols (VER27 §4.13 rule (b) "no reaching around"). Depends on all 8 emitters + iOS project + app bindings, so package resolution cannot be verified without compiling every backend. | §2.3 |
| 8 | **Medium** | **Stage contracts are stringly.** Layout validation receives the interface as JSON text (`validate(def, interface_json: Option<&str>)`), style receives the part map as JSON text; each re-parses with `serde_json` and **treats unparseable JSON as an empty set** (`moslayout-compiler/src/lib.rs:2326-2329`, `mosstyle-compiler/src/lib.rs:1178-1183`). Expressions are `LayoutPropValue::Expr(String)` ("Backends parse it themselves", `moslayout-compiler/src/lib.rs:609-624`): 344 `LayoutPropValue::Expr` sites and ~180 expr-handling fns across 8 emitters + resolver. Style values are raw `String` (`StyleProp { name, value: String }`), contradicting UI90 §3.5 ("passes the emitters typed values, not strings"); 0 of 54 `mosaic-package.toml` opt into `[styles] version = 2`. | §1.3 |
| 9 | **Medium** | **Error model is inconsistent and position-poor.** Three sibling `CompileError { kind, message }` types with no span field; mosmodel maps syntax errors to `UnknownConstruct`, moslayout/mosstyle to `InternalError` (verified: a user typo surfaces as `kind: InternalError`). The depth-limit error always reports `1:1`. Builder flattens typed errors to `String` (`BuildError::Manifest(String)`, `PipelineError{error:String}`) and reports only `errs[0]` (6 sites). Layout IR "carries no spans" (publishing-v1 §10 Phase 1b) so call sites are path strings. | §8 |
| 10 | **Medium** | **Tests that never run.** `mosaic-compile/BUILD` is `cargo build -p mosaic-compile` only; its 34 tests (16 unit + 18 integration) are not run by BUILD or any workflow (they pass when run manually). `mosaic-driver` has 0 tests and no consumer in CI/scripts. | §4 |
| 11 | **Medium** | **Evidence ladder is E1-only.** 0 property tests, 0 fuzz targets, 0 `.warrant` files, 0 golden/snapshot tests, 0 coverage gates across all 14 packages; no shared conformance corpus for .mil/.mll/.msl or `.mosaic` (13 language ports of the legacy lexer/parser exist). Builder tests are mostly substring checks (679 `assert!(…contains(…))` vs 264 `assert_eq!`). | §4 |
| 12 | **Medium** | **Two systems, one name.** "System A" (`.mosaic` → lexer → parser → analyzer → `MosaicVM` → `MosaicRenderer`, UI00/UI01) has exactly **one** `.mosaic` file in the repo (microbenchmark testdata) yet keeps 4 Rust crates, legacy paths in 4 emitters and `mosaic-compile`, a microbenchmark (VER07p) that measures only System A, and ports in 13 languages. "System B" (`.mil/.mll/.msl`, 122/128/189 files) is the live product. UI16 §2's `MosaicEmitter` trait does not exist; UI23 `.mospipeline` is "Planned" (0 code hits). | §1, §3 |
| 13 | Low-Med | **Duplicated tables / logic across siblings:** two kernel-primitive lists have drifted (`moslayout` `PRIMITIVES` 37 entries incl. `Scroll`; resolver `KERNEL_PRIMITIVES` 36, no `Scroll`); two dependency locators in one crate (`build()` by directory name, `LayoutPackageResolver` by manifest-name scan; publishing-v1 §2.2 documents the disagreement); per-backend dispatch duplicated between `mosaic-compile::run_pipeline` (780-line fn) and the builder (`compile_one_component`, 169 `Backend::` refs); three front ends copy the same lexer/parser/depth-guard scaffolding with different caps (170/200/100/default). Emitters `html`, `xaml`, `swiftui` list `mosaic-package-resolver` under `[dependencies]` though only `tests/` use it, so fs:read/list joins their shipped closure. | §3 |
| 14 | Low | `mosaic-compile` loads its CLI spec from `code/specs/mosaic-compile.json` at run time via upward search (`main.rs:48-104`): the shipped binary does not work outside a repo checkout. `mosaic-dev` (Storybook-like dev server) has no `required_capabilities.json` (spawns npx/swift/qmlscene, listens on 127.0.0.1, watches fs); its static server's `..` substring check would not stop `/C:/…` absolute-path joins on Windows (hypothesis, not tested on Windows). | §5, §6.4 |

What is genuinely good: the three live front ends (`mosmodel`, `moslayout`,
`mosstyle`) and the manifest parser survived 20,000 mutation-fuzz iterations
each with **0 panics** (max 16 ms per input), scale linearly (16,000 siblings in
662 ms; 16,000 style parts in 379 ms), have parse-depth guards backed by
measured stack tests, and their IR types derive `Serialize`/`Deserialize`. The
manifest validator's SafeX checked patterns match SAFEX07. The resolver has
cycle detection, symlink-escape checks (`verify_inside_package`) and error caps
(`MAX_REPORTED_ERRORS = 100`). The builder's name/path validation and
write-collision guard are careful. All existing test suites pass (§4.1). No
`unsafe`, no FFI, no monkey patching (CI-S16 inventory: 0 findings in scope).

---------------------------------------------------------------------------

## 1. Pipeline map and stage contracts

### 1.1 The live pipeline ("System B")

```
 .mil text ─► mosmodel_compiler::compile(&str)
              tokens: Vec<lexer::Token> (generic) ─► GrammarASTNode (generic, rule names are strings)
              ─► MosmodelComponent  [Serialize+Deserialize]  + descriptor_json: String + rust_binding: String
                                       │ (passed DOWNSTREAM AS JSON TEXT)
 .mll text ─► moslayout_compiler::compile(&str, interface_json: Option<&str>)
              ─► LayoutDef{ root: LayoutNode }  [Serde]  + parts + part_map_json: String
                   LayoutPropValue::Expr(String)  ← expressions are re-tokenised source text
                                       │
 pkg graph  ─► mosaic_package_resolver::LayoutPackageResolver::resolve(&mut LayoutDef)
              (reads manifests + dep .mil/.mll from disk, compiles them, inlines in place,
               folds expressions by text rewriting, returns PartRename list)
              NO "ResolvedPackageGraph" type: the output is the mutated LayoutDef.
                                       │ part_map_json (TEXT)
 .msl text ─► mosstyle_compiler::compile_with_tokens(&str, part_map_json: Option<&str>, &TokenOverrides)
              ─► StyleDef { parts: [PartStyle { base: [StyleProp{name, value: String}] }] } [Serde]
              dependency styles MERGED IN THE ARTIFACT BUILDER (not in mosstyle)
                                       │
 compose   ─► mosaic_package_artifact_builder::ComposedComponent { model, layout, style }
              [Debug, Clone only — NOT serialisable]
                                       │
 emit      ─► mosaic_emit_<b>::pipeline::from_pipeline(&MosmodelComponent, &LayoutDef, &StyleDef)
              (+ per-backend *_with_options / *_variant functions; no common trait)
```

| Boundary | Type | Typed? | Serialisable? | Independently testable? | Notes |
|---|---|---|---|---|---|
| source → tokens | `Vec<lexer::token::Token>` | generic | no | yes (tokenize is pub) | shared grammar-tools lexer |
| tokens → AST | `GrammarASTNode` | **untyped CST** (rule names as strings) | no | yes | analyzers walk by string rule names |
| AST → IR (.mil) | `MosmodelComponent` | yes | yes | yes | also emits `descriptor_json` and a Rust binding string (backend concern in front end) |
| IR(.mil) → .mll validation | `Option<&str>` JSON | **no** | text | yes | malformed JSON → empty sets |
| AST → IR (.mll) | `LayoutDef` | mostly; `Expr(String)` untyped | yes | yes | |
| .mll → .msl validation | `Option<&str>` JSON | **no** | text | yes | malformed JSON → empty set |
| package graph | in-place `&mut LayoutDef` | partial | n/a | only with a real filesystem | resolver does I/O itself |
| AST → IR (.msl) | `StyleDef` | names typed, **values strings** | yes | yes | v2 checker exists (`v2::check`) but opt-in, unused |
| compose → emit | `ComposedComponent` / three refs | yes | **no** | only via builder (fs) | |

**Entangled stages**: (a) package resolution + dependency compilation + expression
substitution + version/declaration checks + disk discovery, all in the resolver;
(b) style merging, degradation analysis, emitter dispatch, project scaffolding,
runtime bundling and host-effects/assets in the builder; (c) single-component
compile-and-emit duplicated in `mosaic-compile::run_pipeline` (lines 703-1483).

### 1.2 Grammar ↔ generated code

Rebuilt `code/programs/rust/grammar-tools` (release, scratch target) and regenerated:

| Grammar | Committed file | Diff (non-comment lines) |
|---|---|---|
| `mosaic/mosaic.tokens` | `mosaic-lexer/src/_grammar.rs` | 4 (import list only; benign) |
| `mosaic/mosaic.grammar` | `mosaic-parser/src/_grammar.rs` | **28 — semantic** (`enum_value` alternative order + line numbers) |
| `mosmodel/*` | `mosmodel-compiler/src/_grammar.rs` | 0 |
| `moslayout/*` | `moslayout-compiler/src/_grammar.rs` | 0 |
| `mosstyle/*` | `mosstyle-compiler/src/_grammar.rs` | 0 |

`grammar-tools validate` passes all four (mosaic: warning "Token 'COMMA' defined
but never used"). `moslayout-compiler/src/bin/regen_grammar.rs` is a second,
redundant generator (CI uses `grammar-tools generate-rust-compiled-grammars`),
and it is the only reason that library package's manifest declares fs:write and
proc:exec.

### 1.3 Spec ↔ code drift (sampled)

- UI16 §2: "Every backend emitter must implement the `MosaicEmitter` trait" — no
  such trait exists (grep `trait .*Emitter` in scope/emitters: 0). Dispatch is a
  hand-written `match` in two places.
- UI16 describes a four-crate pipeline ending in `mosaic-driver`; production
  uses `mosaic-compile` + builder; `mosaic-driver` is unused outside specs.
- UI01: "a generic VM all backends share" — true only for System A; System B
  emitters do not use `MosaicVM`/`MosaicRenderer` (only `emit-html/react/webcomponent` `lib.rs` legacy paths do).
- UI23: Status "Planned"; `.mospipeline` 0 hits in Rust.
- UI90 §6 step 2 done (v2 checker, `MOSAIC_STYLE_FINDINGS`), but §3.5 "typed
  values to emitters" not done; 0/54 packages on style v2.
- mosaic-unbound-slot-semantics-v1: status "PROPOSED … No code changes", but
  `LayoutResolveError::SlotBindingMissing` is implemented and cites it.
- mosaic-package-publishing-v1: PROPOSED; Phase 1/1b partially built
  (version checks, `UndeclaredPackageReference`), `AmbiguousPackage`, lockfile,
  `.mospkg`, integrity: not built (0 hits).
- SAFEX07: matches code (six `OnceLock<Result<CheckedPattern,_>>` patterns,
  `lib.rs:764-826`; `regex` dev-only; budgets `lib.rs:683-700`).

---------------------------------------------------------------------------

## 2. Size and cohesion

### 2.1 LOC per file (production = up to first `#[cfg(test)]`)

| Crate | File | Total | Prod | Tests (#[test]) |
|---|---|---|---|---|
| mosaic-lexer | lib.rs / _grammar.rs | 445 / 178 | 107 | 20 |
| mosaic-parser | lib.rs / _grammar.rs | 588 / 204 | 143 | 19 |
| mosaic-analyzer | lib.rs | 1,049 | 763 | 15 |
| mosaic-vm | lib.rs | 663 | 393 | 9 |
| mosmodel-compiler | lib.rs / _grammar / fixtures | 1,952 / 314 / 132 | 1,287 | 52 |
| moslayout-compiler | lib.rs / _grammar / bin | 4,831 / 459 / 41 | 2,363 | 114 |
| mosstyle-compiler | lib.rs / v2.rs / _grammar | 2,828 / 496 / 289 | 1,502 + 319 | 69 |
| mosaic-package-manifest | lib.rs / version.rs / layouts.rs | 3,013 / 720 / 380 | 1,371 / 461 / 222 | 81 |
| mosaic-package-resolver | lib.rs | **7,024** | 3,525 | 92 |
| mosaic-package-artifact-builder | lib.rs (+5 tests/ files, 820 lines) | **25,922** | **11,460** | 355 + 14 |
| mosaic-compile | main.rs (+7 tests/ files, 1,088) | 2,356 | 1,956 | 16 + 18 |
| mosaic-driver | main.rs | 205 | 205 | 0 |
| mosaic-microbenchmark | lib.rs + bin | 519 + 19 | 325 | 4 |
| mosaic-dev (program) | main.rs / lib.rs | 683 / 790 | — | 15 |

### 2.2 God functions (longest, production)

- builder: `emit_project_shell` 882, `build_compose_main_kt` 493, `build_package_inner` 397, `emit_index_file` 332, `compile_one_component` 321, `build_flutter_runtime_hook` 300, `analyze_package_degradations_with_runtime_and_tokens` 287, `ignored_native_property` 230, `qt_main_with_startup_states` 223, `collect_native_degradations` 202.
- mosaic-compile: `run_pipeline` **780**, `run` 327, `run_pkg` 228.
- resolver: `locate_dependency` ~190 (incl. adjacent items), `load_component` 106, `build` 105, `substitute` 92, `expression_pieces` 92.
- moslayout: `validate_node` 273, `validate_for_node` 188, `analyze_node` 113, `extract_prop` 111.
- mosstyle: `validate_impl` 126, `bind_slot_states` 109. mosmodel: `validate` 130.

### 2.3 Responsibilities inside the two big crates

**mosaic-package-artifact-builder** (approx. production LOC by function-name class):
Android/Compose shell 2,248 · misc/`emit_project_shell` etc. 1,803 · Flutter 1,061 ·
degradation analysis 916 · composition/build orchestration 810 · iOS/SwiftUI 719 ·
Qt 639 · style/tokens merge 579 · web/index 445 · fs safety/validation 439 ·
XAML 368 · host effects/assets 328 · variants/namespacing 257 · runtime-library
bundling 212. Also: three thread-local write registries; mtime stamping
(`FileStamp`, `lib.rs:5312`); emitted Dart hooks that `Process.run('lipo', …)`
(`lib.rs:1970-2010`) — generated-artifact capabilities nobody declares.
Public surface: 14 `pub fn` with combinatorial names (`build_package_with_profile_runtime_and_tokens`,
`compose_component_with_model_and_tokens`, …) — an options-struct explosion.

**mosaic-compile**: CLI parsing via runtime-loaded JSON spec; legacy System A
mode (analyze → VM → 4 backends); pipeline mode (single component, 8 backends,
each with its own project-shell writes: `main.tsx`, `App.swift`, `main.dart`,
`widget_test.dart`, Compose shell…); `pkg` mode (delegates to builder); `describe`
JSON; layout-variant path resolution with its own `is_safe_segment`; fixtures
parsing. Effectively a second builder.

**mosaic-package-resolver**: tag table (`build`), two locators, manifest
reading, dependency `.mil`/`.mll` compilation, inlining/substitution with
hygiene and expression folding (`ExprFolder`, `Hygiene`, `CalleeScope`),
version checks, declared-dependency checks, slot-binding checks, error capping.

---------------------------------------------------------------------------

## 3. Layering

Dependency graph (in-scope, path deps):

```
grammar-tools, lexer, parser, state-machine, directed-graph   (shared infra)
  ├─ mosaic-lexer ─ mosaic-parser ─ mosaic-analyzer ─ mosaic-vm        (System A)
  ├─ mosmodel-compiler (+serde, serde_json, bounded-json)
  │    └─ moslayout-compiler (+serde, serde_json)
  └─ mosstyle-compiler (+serde, serde_json)
regex-engine, toml, serde ─ mosaic-package-manifest
manifest + mosmodel + moslayout ─ mosaic-package-resolver
resolver + manifest + mosmodel + moslayout + mosstyle
   + ALL 8 emitters + mosaic-app-bindings + mosaic-ios-project ─ mosaic-package-artifact-builder
builder + emitters + System A crates + cli-builder ─ mosaic-compile
mosmodel + moslayout + mosstyle ─ mosaic-driver
builder + manifest + mosmodel + clap/notify/tiny_http/tempfile ─ mosaic-dev
```

Problems:
- **Upward/sideways coupling**: the package layer (builder) depends on every
  backend and on platform project generators; 81 distinct emitter-internal
  symbols used (e.g. `mosaic_emit_xaml::pipeline::layout_root_is_dialog`,
  `…::host_table_has_native_semantics`, `…::SHELL_RESERVED_NAMES`).
- `mosaic-emit-{html,xaml,swiftui}` list the resolver in `[dependencies]` but use it
  only in `tests/` (Cargo.toml comments say so) → resolver's fs:read/list leaks
  into their shipped closure.
- `mosaic-package-manifest` dev-depends on `mosaic-app-runtime` (to pin
  `EnvironmentAxis::wire_name`) — a test-time edge from the lowest package layer
  to the runtime.
- No cycles found. Duplications: kernel primitive lists (drifted: `Scroll`);
  two locators; three front-end scaffolds; backend dispatch in two crates;
  three CLIs (`mosaic`, `mosaic-compile`, `mosaic-dev`) with overlapping pipelines;
  expression handling re-implemented per emitter.

---------------------------------------------------------------------------

## 4. Evidence ladder

### 4.1 Tests (ran them; all green)

| Crate | Result (incl. doctests) |
|---|---|
| mosaic-lexer | 22 passed |
| mosaic-parser | 29 passed |
| mosaic-analyzer | 16 passed |
| mosaic-vm | 10 passed |
| mosmodel-compiler | 53 passed |
| moslayout-compiler | 129 passed |
| mosstyle-compiler | 70 passed |
| mosaic-package-manifest | 84 passed |
| mosaic-package-resolver | 92 passed |
| mosaic-package-artifact-builder | 355 + 15 integration passed (36 s wall incl. build) |
| mosaic-compile | 16 + 18 passed — **but BUILD only runs `cargo build`** |
| mosaic-driver | 0 tests |

### 4.2 Rungs

| Rung | State in scope | Evidence |
|---|---|---|
| E0 caps | manifests exist for 13/14; analyzer fails 10/14; not in CI | §5 |
| E1 unit | present everywhere except driver; builder tests are mostly fs-tempdir + substring checks (268 tempdir uses, 176 `build_package*` calls, 679 `contains` asserts) | grep counts |
| E2 integration | builder `tests/` (5 files), compile `tests/` (7 files, not run), resolver repo-wide corpus tests (`every_repository_layout_binds_every_required_slot`, `every_repository_requirement_is_satisfied`) | |
| E3 property | **none** (grep proptest/quickcheck/pbt in scope: 0; repo has a Rust PBT in `test-bootstrap`) | |
| E4 fuzz | **none** in repo; my ad-hoc mutation fuzz: .mil/.mll/.msl/manifest 0 panics, `.mosaic` 18,298/20,000 | probe |
| E5 formal / bounds | none; depth caps documented by measurement only | |
| Golden/snapshot | none in core | grep |
| Conformance corpus | none shared for the language front ends (13 ports of `.mosaic` lexer/parser, 6 of analyzer/VM) | find |
| Microbenchmarks | `mosaic-microbenchmark` (VER07p) — System A tree walk only | Cargo.toml deps |
| `.warrant` | 0 | find |
| Coverage gate | 0/14 BUILD files (40 other Rust BUILDs have one) | grep |

---------------------------------------------------------------------------

## 5. Capabilities (rules 16-19, VER00 §8) and the Dec-2026 manifests

Manifests came from PR #21992 (analyzer), #21995 "five mosaic crates (M1)"
(lexer, parser, vm, compile, driver; also edited `mosaic-compile/src/main.rs`,
`mosaic-driver/src/main.rs`), #22002 "13 mosaic app/package/compiler crates (X3
batch 3)" (manifest, resolver, builder, mosmodel, moslayout, mosstyle,
microbenchmark, …). Schema v1, all valid shape.

### 5.1 Hand check of production code vs manifest

| Crate | Declared | Production reality | Verdict |
|---|---|---|---|
| lexer/parser/analyzer/vm | `[]` | no host calls | accurate |
| mosmodel/mosstyle | `[]` | no host calls (printlns are doc comments) | accurate |
| moslayout | fs r/w `*`, proc exec rustfmt, stdout — "regen_grammar dev bin only" | library pure; bin does all four | accurate, but a dev bin inflates the package's shipped capability set; redundant with grammar-tools |
| manifest | fs read `*` (parse_path) | 1 `read_to_string` | accurate; the entry point is unnecessary in a library |
| resolver | fs read/list `*` | canonicalize/read_dir/read_to_string/exists | accurate |
| builder | fs read/write/create/delete/list `*` | 67 prod `fs::` uses incl. `remove_dir_all` | accurate; FileStamp mtimes argued as "metadata", analyzer calls it time:read |
| compile | fs r/w/create/list `*`, env (args, current_dir, current_exe, MOSAIC_STYLE_FINDINGS), stdout, proc signal | matches (`main.rs:63-85,1708,1865-1907`) | accurate for own code; transitive fs:delete via builder relies on closure union |
| driver | fs read, stdout, env args, proc signal | matches | accurate |
| microbenchmark | fs, env GIT_REVISION… | `std::process::id`, `ExitCode`, `remove_file` not declared | under-declared per analyzer |
| mosaic-dev | **no manifest** | proc exec (16), net listen, fs, threads, time | missing |
| mosaic-vm manifest text | "mosaic-analyzer carries no manifest yet — X3 backfill scope" | analyzer has had one since #21992 | stale prose |

### 5.2 Machine check (`ca-capability-analyzer-rs --dir`, built from `code/packages/rust/ca-capability-analyzer`)

| Package | Exit | Findings |
|---|---|---|
| mosaic-lexer, analyzer, vm, mosstyle, driver | 0 | — |
| mosaic-parser | 1 | 2× CAP003 (macro_rules path splice, `lib.rs:508`), 2× thread:spawn (test depth guards) |
| mosmodel-compiler | 1 | 2× thread:spawn (tests) |
| moslayout-compiler | 1 | 2× CAP003 (`lib.rs:4458`), 2× thread:spawn (tests) |
| mosaic-package-manifest | 1 | env temp_dir, process::id, fs write/delete (tests, `lib.rs:2029-2040`) |
| mosaic-package-resolver | 1 | 43 fs:create + 4 fs:write (all tests, ≥ line 3572) |
| mosaic-package-artifact-builder | 1 | 9 **production** time:read (FileStamp, `lib.rs:4934-5325`); tests: 14 time, 4 proc, 2 env; 4× CAP003 `include` in macro args (`lib.rs:22112, 23569, 23640`) |
| mosaic-compile | 1 | time:read, 6× fs:delete (tests, `main.rs:2009-2354`) |
| mosaic-microbenchmark | 1 | proc ExitCode/id, fs:delete |
| mosaic-dev | 1 | 64 undeclared (proc exec 16, stdout 19, fs 16, time 7, signal 5, thread 1) |

Root cause: manifests say "tests-only I/O is not declared"; VER08a §(line 68)
analyses `#[cfg(test)]` as ordinary code, and `tests/` is a known gap (G-5).
Either declare test I/O, move test helpers behind an injected fixture
capability, or change VER08a — but today the manifests and the analyzer
disagree, and nothing in CI notices.

### 5.3 Architectural gap (rule 17/18, VER00 §8.6.4)

All fs grants use `"target": "*"`. The libraries do not accept capabilities;
they *are* the ambient authority. Concrete consequences: thread-local write
registries; ancestor-walking search paths reaching any `packages/` dir up to `/`;
OS-order first-match package selection; tests that need real temp dirs
(268 uses in builder tests). The fix is the building-block split in §9:
`PackageSource` (read-only, scoped to declared roots) and `ArtifactSink`
(write-only, scoped to the output root) injected at the CLI boundary.

---------------------------------------------------------------------------

## 6. Robustness on untrusted input

Untrusted inputs: a dependency's `mosaic-package.toml`, `.mil`, `.mll`, `.msl`,
token-palette JSON; directory contents of search roots; `.mosaic` (legacy CLI).

### 6.1 Front ends
- Parse-depth caps: mosaic-parser 170, mosmodel 200, moslayout 100, mosstyle
  `DEFAULT_MAX_RULE_DEPTH`; each verified to fail cleanly (moslayout 100,000-deep
  Box: error in 138 ms; 100,000 unary `!`: 80 ms; mosmodel `list<` ×100,000: 166 ms).
- Usability side-effect: moslayout rejects **10 nested parentheses** in an
  expression (the cap counts rule frames, ≈10 per paren level) with
  "input nests deeper than the supported limit (100)" at position `1:1`.
- No input-size limits anywhere (grep `MAX_(SOURCE|INPUT|BYTES|NODES)`: 0);
  `read_to_string` on dependency files is unbounded. Scaling measured linear.
- Fuzz (20,000 mutations each, seeds = all repo files of that kind):
  .mil 0 panics, .mll 0, .msl 0, mosaic-package.toml 0 (30,000), .mosaic 18,298.
- TOML nesting is bounded by the third-party `toml` crate (1,000,000 `[` →
  clean error in 5 ms). Third-party `toml`/`serde` parse untrusted dependency
  manifests (VER00 §8.1 rule 3: third-party = unbounded capabilities).

### 6.2 Legacy `.mosaic`
`tokenize`, `parse` panic by design (doc comments say "# Panics"); `analyze`
wraps them in a `Result`-returning API, which is a contract lie. Plus the grammar
drift in §1.2. `mosaic-compile` legacy mode feeds user files straight in.

### 6.3 Package graph (resolver/builder)
- Composed depth unbounded → native stack overflow abort (finding #1).
- Composed size unbounded → exponential blow-up (finding #2). The resolver
  caches per (package, component) but clones the inlined subtree per mount.
- Ambiguous packages: first `read_dir` match wins; unparseable manifests are
  silently skipped during the scan (`scan_for_package`, `lib.rs:1762-1785`).
- Good: cycle detection (`visiting` stack), `verify_inside_package` canonical
  containment check, kebab/Pascal validation of names before path joins, error
  caps, symlink-aware runtime-library copying in the builder.
- `Mutex` used for single-threaded caches with `.lock().unwrap()` (poison → panic); `RefCell` would do.

### 6.4 mosaic-dev
Binds `127.0.0.1` only; `..`-substring refusal; leading slashes stripped, so
POSIX absolute paths are neutralised. On Windows, `/C:/x` → `C:/x` → `Path::join`
replaces the base: arbitrary local file read by any local client (not tested).

`unsafe`: none in scope (analyzer: unsafe_code=absent for all 14).

---------------------------------------------------------------------------

## 7. Monkey patching / global state

`python3 code/scripts/monkey_patch_policy.py inventory` (19,814 lines repo-wide):
0 findings in scope. No `set_var`, `set_current_dir`, `static mut`. Global state:
manifest's six `OnceLock` compiled patterns (fine, immutable); builder's three
`thread_local!` mutable registries (design smell, see §5.3).

## 8. Error model

- System A: `AnalyzeError(pub String)`, `VmError(pub String)` + panics.
- System B: three different `CompileError{kind,message}`; no span field; syntax
  errors classified as `UnknownConstruct` (mosmodel) or `InternalError`
  (moslayout, mosstyle); depth errors at `1:1`.
- Resolver: rich typed `LayoutResolveError` (good) but call sites are layout
  paths, not spans; `ResolveError::Io(String)`.
- Builder: typed enum whose payloads are mostly `String`; `errs[0]` truncation
  ×6; `From<ManifestError>` stringifies.
- Silent degradations: malformed interface/part-map JSON → empty sets; style
  unmatched parts reported only via `unmatched_parts` side API; non-v2 style
  findings only counted unless `MOSAIC_STYLE_FINDINGS=1`.

## 9. Docs hygiene

README, CHANGELOG (builder uses `CHANGELOG.d/` with `_meta.md`, 107 shards),
BUILD present for all 14. Literate doc comments are extensive (good), but many
READMEs/spec headers describe superseded architecture (mosaic-compile README leads
with the `.mosaic` "System A" flow). `mosaic-dev` lacks `required_capabilities.json`.

---------------------------------------------------------------------------

## 10. Proposed decomposition into verified building blocks (leaf → root)

Principle (VER27 §4.13): each block states a contract; the block above assumes
exactly that contract and never reaches around it. Every block below is pure
unless marked [cap], and every [cap] block receives a narrow injected interface.

| Order | Block (crate) | Contract it must carry | Evidence to add first |
|---|---|---|---|
| L0 | `mosaic-diagnostics` (new, tiny) | `Diagnostic { code, severity, span: Span{file_id, byte_start, byte_end, line, col}, message }`; one code registry for all three languages; no panics anywhere above this line | unit; exhaustive code table test |
| L0 | `mosaic-limits` (new, tiny) | one `Budget { max_source_bytes, max_depth, max_nodes, max_composed_depth, max_composed_nodes, max_packages }` threaded through every stage; exhaustion is a `Diagnostic`, never an abort | property: every stage returns Err (not panic/abort) when any budget is exceeded |
| L1 | `mosaic-syntax` (merge of the three front-end scaffolds; mosmodel/moslayout/mosstyle grammars stay separate) | `parse_<lang>(&str, &Budget) -> Result<Ast, Vec<Diagnostic>>`; total, panic-free, spans preserved; generated `_grammar.rs` byte-equal to `code/grammars/*` (CI) | fuzz targets per language (seeded with the 439 repo files); round-trip property (parse∘print = id on normalised AST); grammar-regen check extended to every grammar |
| L1 | `mosaic-expr` (new; extracted from resolver + 8 emitters) | typed expression AST for the `.mll` `expr` non-terminal; parser, printer, free-variable/binding substitution with hygiene, constant folding | properties: print∘parse round-trip, substitution capture-avoidance, folding preserves evaluation; one shared conformance corpus consumed by all emitters |
| L2 | `mosmodel-ir`, `moslayout-ir`, `mosstyle-ir` (analysis only) | typed IRs with spans; `.mll` validation takes `&InterfaceIr` (not JSON); `.msl` takes `&PartMap` (not JSON); style values typed (UI90 §3.2 value types) | golden JSON snapshots of IR for every repo source file (the conformance corpus other language ports can share) |
| L3 | `mosaic-package-manifest` (keep; drop `parse_path`) | `parse(&str, &Budget) -> Result<MosaicPackage, ManifestError>`; pure | fuzz target; property: accepted manifests re-serialise to equivalent ones |
| L3 | `mosaic-package-source` [cap] (new interface + fs adapter) | trait `PackageSource { list_packages(), read_manifest(pkg), read_source(pkg, comp, kind) }` scoped to declared roots; deterministic order; ambiguity is an error | in-memory fake for all upper-layer tests; adapter tests for symlink escape, ambiguity, size caps |
| L4 | `mosaic-package-graph` (from resolver) | `resolve(consumer, &dyn PackageSource, &Budget) -> Result<ResolvedGraph, Vec<Diagnostic>>`: versions, declared deps, cycles, one locator; `ResolvedGraph` is serialisable | property: random DAGs never abort, size/depth budgets enforced, result independent of directory order |
| L5 | `mosaic-compose` (from resolver substitution + builder style merge) | `compose(&ResolvedGraph, component, variant, theme, tokens) -> ComposedComponent` (serialisable, the single emitter input) | golden snapshots of `ComposedComponent` for every exported component in the repo; property: inlining preserves slot/emit bindings, part renames are injective |
| L6 | `mosaic-emit-api` | `trait MosaicEmitter { fn emit(&ComposedComponent, &EmitOptions) -> Result<EmitOutput{files: Vec<(RelPath, Bytes)>, degradations}, Vec<Diagnostic>> }` (UI16 §2 made real); degradation facts exported through the trait instead of 81 ad-hoc internals | conformance harness run against every emitter (other auditors' scope) |
| L7 | `mosaic-project-<platform>` (split out of builder: android, flutter, ios, qt, xaml, web) | `fn project_files(&PackageBuild, &ProjectOptions) -> Vec<(RelPath, Bytes)>`; declares the capabilities of the code it generates | golden file trees; E6 runs on real platforms |
| L8 | `mosaic-package-build` (what remains of the builder) | orchestration only: graph → compose each export → emitter → project → `ArtifactSink` [cap] (write-only, scoped to output root; replaces thread-locals) | integration tests with in-memory sink; no fs in library |
| L9 | CLIs: one `mosaic` binary (merge `mosaic-compile`, `mosaic-driver`; `mosaic-dev` as a subcommand or separate app) | application boundary: builds the concrete fs/env/proc capabilities, embeds its CLI spec (no runtime repo lookup) | BUILD runs its tests; manifest passes `ca-capability-analyzer-rs` in CI |

System A (`mosaic-lexer/parser/analyzer/vm` + 13 language ports): decide
explicitly. Either (a) freeze and mark deprecated (it has one test input and no
product consumer), or (b) if it is kept as a teaching artifact, make it total
(`Result`, no panics), regenerate the grammar, add the regen check, and give the
ports a shared conformance corpus. It should not stay half-alive inside
`mosaic-compile` and four emitters.

Verification order: diagnostics/limits → syntax (fuzz + regen gate) → expr →
IRs (golden corpus) → manifest → package-source fake → graph (property tests
with budgets: closes findings #1, #2, ambiguity) → compose → emit-api →
projects → build → CLI. Each step can land while the old code keeps working,
with the old function delegating to the new block.

### Immediate low-cost fixes (no redesign needed)
1. Add a composed-depth and composed-node budget to `LayoutPackageResolver` (closes #1, #2).
2. Make `mosaic_analyzer::analyze` call `GrammarParser::parse` and propagate errors; regenerate `mosaic-parser/src/_grammar.rs`; add `mosaic` to the CI regen loop.
3. Change `mosaic-compile/BUILD` to `cargo test -p mosaic-compile`.
4. Run `ca-capability-analyzer-rs` for these packages in CI and reconcile the "tests-only" convention with VER08a.
5. Make malformed interface/part-map JSON an error; classify syntax errors as a user error kind, not `InternalError`.
6. Move `mosaic-package-resolver` to `[dev-dependencies]` in three emitters; reconcile kernel primitive lists into one exported constant.
