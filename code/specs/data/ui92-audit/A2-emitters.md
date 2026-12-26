# A2 — Mosaic backends (code generators) audit

Scope: `code/packages/rust/mosaic-emit-{react,webcomponent,html,paint,qt,swiftui,compose,flutter,xaml}` and
`code/packages/typescript/mosaic-ir-to-layout`. Repo HEAD `aade1bf9c6`. Repository not modified.

**What I did.** I read the specs, Cargo manifests, capability manifests and BUILD files. I measured LOC, functions and
duplication with string-aware brace-matching scripts. I also built a scratch harness:
`/tmp/claude-0/s/343238912769/scratchpad/a2/harness`, with its own `CARGO_TARGET_DIR` in the scratchpad. It links the three IR compilers and all 8
`from_pipeline` emitters, and I fed it crafted `.mil/.mll/.msl` triples (in `.../a2/cases/`). I ran the
react/webcomponent/html/qt test suites (all pass: 261/149+10/168+6/308+2).

**Not checked.** compose/flutter/swiftui/xaml/paint test runs. Real-toolchain compiles of the hostile outputs. A browser
execution of the XSS path. A central Rust coverage gate.

**`mosaic-emit-win32` does not exist.** There is a spec (`code/specs/mosaic-emit-win32.md`, "Specification (draft)")
and only unrelated `win32-event-loop`/`window-win32` crates.

---

## 0. Headline findings (ranked)

1. **HIGH — HTML backend: an authored string literal can create an unescaped-HTML sink (XSS).**
   - The HTML fragment is a Mustache template. The project runtime `main.js` runs
     `root.innerHTML = renderTemplate(template, props)`
     (`mosaic-emit-html/src/pipeline.rs:616,1049`), and the triple mustache `{{{key}}}` inserts
     `trustedHostHtml(value)` = `String(value)` unescaped (`pipeline.rs:1244-1262`).
   - The `Expr`/`Keyword` Text paths escape braces (`escape_mustache_braces`, `pipeline.rs:2011,2028`). The
     **`String` literal path does not** (`pipeline.rs:~1990-1998`, `escape_html_text` only).
   - Verified: `Text ( content: "{{{title}}}" )` emits `<span>{{{title}}}</span>`
     (`cases/Xss.*`). At runtime the ordinary *text* slot `title` is then inserted as raw HTML.
   - The same gap lets a literal `{{m}}` silently become a placeholder (content spoofing).
   - Not executed in a browser; the static trace is complete.
2. **HIGH — No shared lowering contract; ~70k production LOC of re-implemented lowering across 8 crates.**
   - All 8 pipeline emitters take the same triple `(&MosmodelComponent, &LayoutDef, &StyleDef)`.
   - There is no trait (UI16 §2 specifies `MosaicEmitter`; grep finds no implementation). Error enums, `EmitOptions`
     and result types differ per crate. Every backend re-parses `LayoutPropValue::Expr(String)` itself, as
     `moslayout-compiler/src/lib.rs:611-623` says: "Backends parse it themselves for now".
   - Duplication metrics are in §3.
3. **HIGH — Capability/degradation knowledge lives outside the emitters.**
   - The record is a hand-written second copy in `mosaic-package-artifact-builder/src/lib.rs`, a 25,922-line file
     (`collect_native_degradations` `:3011-3245`, `ignored_native_property` `:3247+`, `host_button_drops_children`
     `:2994`). It re-derives each emitter's behaviour from predicates the emitters export.
   - There is no single machine-readable support matrix.
   - Style drops are recorded but **non-gating**. The only gate is a TaskApp-specific Python ratchet
     (`code/scripts/taskapp_native_control_contract.py` `STYLE_DROP_BASELINES`, now 272 allowed drops: xaml 29,
     swiftui 57, compose 40, qt 77, flutter 69).
   - The web backends (react/webcomponent/html) report no style drops at all.
4. **HIGH — The kernel roster and the emitters disagree.**
   - `HostSwitch` is a kernel primitive (`moslayout-compiler/src/lib.rs:171`) that the compiler accepts.
   - **All 8 emitters reject it** (`UnknownPrimitive`/`UnsupportedPrimitive`, verified `cases/Sw.*`).
   - The roster is a private `const PRIMITIVES` with `#[allow(dead_code)]`, so emitters cannot be checked
     exhaustively against it.
5. **MEDIUM-HIGH — Valid source becomes uncompilable target code; expressions are pasted verbatim.**
   - `If ( when: slot: title == "..." )` compiles, then 7 of 8 backends emit the literal text `slot : title == ...` into
     TSX/JS/Swift/QML/Dart/Kotlin. Only XAML's ExprLowerer rejects it (`cases/out_ex.txt`).
   - Free identifiers reach target code unchecked: `( window . location . href )` is emitted as JS/QML/Swift/Kotlin code.
     It reads ambient globals in JS/QML.
   - Function calls are not parseable, so there is no arbitrary call injection.
6. **MEDIUM — Cross-backend semantic divergence that no conformance corpus catches.**
   - HostLink `href: "/settings"` and `"https:evil"` are accepted by 6 backends and rejected by Qt and XAML. They use
     different URL policies: `has_disallowed_uri_scheme` (denylist, 6 crates) vs `has_allowed_uri_scheme` (allowlist,
     qt+xaml).
   - HostButton children are kept only by html+xaml and silently dropped by the other 6 (verified).
   - A literal `\n` in a Text renders as a newline everywhere except XAML: a raw newline inside an XML attribute
     normalises to a space.
   - A raw U+0001 in a literal reaches all 8 outputs. It is illegal in XAML/XML, so the build fails.
   - The same style on the same tree drops different property sets per backend (§5.3).
7. **MEDIUM — Test evidence is substring assertions only.**
   - There are about 2,400 `#[test]`s, dominated by `.contains(` (4,559 occurrences).
   - There are no whole-output golden snapshots, no property tests, no fuzz targets and no `.warrant` files.
   - There is no cross-backend conformance corpus. Per-backend `conformance/` dirs exist only for compose/qt
     typography and the flutter dialog-host.
   - E6 real-platform evidence is substantial in CI (§6.3).
8. **MEDIUM — The generated code is hard-wired to each platform toolkit** (owner's new requirement; §9).
   - Views call DOM, SwiftUI, Compose, Flutter, QML and WinUI directly. Only the event/state boundary (`dispatch` +
     host bridge) is a seam.
   - SwiftUI finds its host through a reflective global service locator (`NSClassFromString("App.MosaicHost")`).
   - No test renders generated output against a fake host.
9. **LOW-MEDIUM — Hygiene.**
   - The React emitter has 2 needless `unsafe { &*ptr }` raw-pointer derefs for node identity (`react/src/pipeline.rs:864,874`; SAFETY notes present).
   - Thread-local mutable recorders/counters live in library code (`qt pipeline.rs:1843-1958`, `flutter :3053-3110`,
     `html :136`).
   - `dropped_style_properties` returns `Vec::new()` when the emit fails, which reads as "nothing dropped"
     (`qt :2037`, `flutter :3235`).
   - Unit-test modules shell out to `swiftc`/`dotnet`/`flutter` and skip silently when absent (§6.2).
   - mosaic-emit-paint pulls native rasterisers (skia/cairo via `barcode-2d`) into the compiler.

---

## 1. Inventory, contracts, size

| crate | spec | total src LOC | prod LOC (tests stripped) | biggest prod fns (LOC) | pub fns / types | tests |
|---|---|---|---|---|---|---|
| react | UI20 (Implemented, retroactive), UI24 (draft) | 15,080 | 7,056 | `emit_jsx_tree` 439 | 3 / 7 | 261 |
| webcomponent | UI17 (Implemented) | 9,966 | 5,130 | ≤208 | 4 / 6 | 158 |
| html | UI18 (Implemented) | 10,490 | 5,590 | `emit_html_tree` 314 | 8 / 6 | 172 |
| paint | UI22 (Planned→Implementing) | 1,709 | 1,092 | `layout_node` 333 | 8 / 0 | 33 |
| qt | UI21 (**Planned**) | 22,928 | 11,166 | `emit_qml_tree` 372, `emit_root` 270, `build_main_cpp` 244 | 13 / 7 | 310 |
| swiftui | none dedicated (UI16 §2 row only) | 17,982+ | 9,208 | **`swiftui_modifier_chain_with_drops` 741**, `emit_drag_helpers` 417, `emit_view_tree` 403 | 10 / 8 | 283 |
| compose | none dedicated | 17,404 | 9,792 | `compose_box_style` 647, `emit_component` 599, `emit_compose_tree` 349 | 14 / 3 | 235 |
| flutter | none dedicated | 21,420 | 10,587 | `build_runtime_required_main_dart` 551, `emit_container` 398 | 12 / 8 | 293 |
| xaml | mosaic-emit-xaml.md (draft) | 29,326 | 15,502 | `emit_native_table_support_source` 567, `emit_native_drag_support_source` 526, `emit_for` 462 | 16 / 9 | 411 |
| mosaic-ir-to-layout (TS) | UI05 | 762 | 762 | `convert_node` switch (~190) | 3 fns + types | 64 |

**How these were measured.**
- Prod LOC comes from `.../a2/nontest2.py`, which strips `#[cfg(test)] mod` blocks with string-aware brace matching.
- Function sizes come from `.../a2/fns.py`.
- Functions ≥200 LOC: xaml 11, compose 7, flutter 7, qt 7, swiftui 4, react 2, html/wc/paint 1.

**God-files.** Every native backend is a single `pipeline.rs` of 9k–29k lines. Production code and up to ~14k lines of
inline tests are mixed together, alongside embedded multi-hundred-line runtime templates for Dart, C++, C#, Swift
and JS (e.g. `flutter build_runtime_required_main_dart` 551 LOC, `swiftui build_runtime_required_mosaic_host_state`
335 LOC, `xaml emit_runtime_required_main_window_cs` 282 LOC). Inside one file each crate mixes these
responsibilities:
- (a) IR validation
- (b) name mangling and identifier safety
- (c) style → target lowering, plus drop reporting
- (d) primitive lowering, per Host* family
- (e) expression parsing and lowering
- (f) escaping for 1–3 target languages
- (g) project scaffolding (csproj/gradle/pubspec/CMake/Xcode)
- (h) the runtime host shell and bridge templates

**Two IR generations coexist.**
- react, webcomponent, html and paint still ship the legacy single-file `.mosaic` path: `ReactRenderer`,
  `WebComponentRenderer`, `HtmlRenderer` (driven by `mosaic-vm`) and `paint::render_scene(source)` (driven by
  `mosaic-analyzer`), in their `lib.rs` files of 1,048 / 1,134 / 1,272 / 1,709 LOC.
- That path drags lexer/parser/grammar-tools/state-machine/directed-graph into those emitter crates
  (Cargo.toml). The native emitters depend only on the three IR compilers.
- `mosaic-ir-to-layout` (TS) consumes the legacy `MosaicIR` too. It has **no consumer**: only its own package.json
  references it, besides docs/specs.

**Spec drift.**
- UI16 §2 defines `MosaicEmitter` "to be defined in mosaic-vm"; it was never implemented.
- UI21 (Qt) still says *Planned* for a 23k-line shipping backend.
- SwiftUI, Compose and Flutter have no backend spec of their own.
- UI24 (dispatch) is still "draft" although every emitter implements the dispatch union.

## 2. Emitter input contract

- **Pipeline input:** `MosmodelComponent` (mosmodel-compiler) + `LayoutDef` (moslayout-compiler) + `StyleDef`
  (mosstyle-compiler). The type is the same for all 8 pipeline emitters (`from_pipeline` at react `:599`, wc `:781`,
  html `:1506`, qt `:4247`, swiftui `:3544`, flutter `:1791`, compose `:113`, xaml `:507`).
- **Signatures diverge.**
  - XAML adds `registry: Option<&ComponentRegistry>, options: &EmitOptions` and returns `XamlEmitResult` (3 files).
  - The others return a crate-local `PipelineEmitResult {output, component_name}`.
  - Compose has no `from_pipeline_with_options` or `EmitOptions`.
  - Variants come through `from_pipeline_variant` (5 crates).
- **The IR is stringly typed.**
  - `LayoutNode.tag: String`, `props: Vec<LayoutProp{name: String, value}>`.
  - `LayoutPropValue::{SlotRef, EmitRef, Keyword, Number, String, Expr(String)}`.
  - `StyleProp {name: String, value: String}`.
  - There are no source spans in Layout/Style nodes, so emitter diagnostics cannot carry positions.
  - `Expr` is "the reconstructed source substring (tokens joined with spaces)". Each backend has
    its own parser for it (xaml `tokenise_expr`/`parse_or`; the others use ad-hoc string handling). `LayoutPropValue::Expr(` match
    sites: xaml 81, qt 49, react 41, flutter 40, compose 31, swiftui 31, html 26, wc 23.
- **Error model.** Each crate has its own `PipelineEmitError` enum with String payloads and no positions. The variant
  sets differ:
  - compose has no `ComponentNameMismatch` and misuses `UnknownPrimitive("Path missing required prop 'kind:'")`.
  - xaml has 11 variants and is the only one with `UnsupportedExpression`.
- **Driver.** `mosaic-compile/src/main.rs` (2,356 LOC) dispatches with 8 hand-written `match` arms, each building its
  own options struct (`:917-1412`). The artifact builder repeats this.

## 3. Duplication (no shared lowering layer)

Measured with `.../a2/dup.py` and `fns.py`:
- **102 function names** are defined (non-test) in ≥3 emitter crates, totalling **16,427 LOC**.
- **79 function bodies** are byte-identical after whitespace/comment normalisation across ≥2 crates, for **1,424 redundant lines**. Examples:
  - `has_disallowed_uri_scheme` (27 LOC × 6 crates)
  - `to_camel_case_first_lower` (21 × 4)
  - `kebab_to_pascal_case_for_label` (16 × 4)
  - `per_edge_border` (16 × 4)
  - `css_property_needs_px` (101 × 2)
  - `css_declarations` (31 × 2)
  - `escape_interpolation_in_expr` (31 × 2)
  - `find_{slot_ref,keyword,emit_ref,string}_prop` (×3)
- **Host primitive lowering families** are the per-backend re-implementations of each kernel primitive's contract:

| family | crates | total LOC | per-backend LOC |
|---|---|---|---|
| `emit_host_input` | 6 | 1,157 | compose 216, flutter 244, html 111, swiftui 131, wc 148, xaml 307 |
| `emit_host_button` | 6 | 754 | 169/143/101/86/44/211 |
| `emit_host_checkbox` | 6 | 713 | |
| `emit_host_navigation_split` | 6 | 665 | |
| `emit_host_dialog` | 6 | 595 | |
| `emit_host_link` | 6 | 589 | |
| `emit_host_radio` | 6 | 572 | |
| `emit_host_slider` | 6 | 525 | |
| `emit_host_number_input` | 6 | 516 | |
| `emit_host_draggable` / `drop_target` | 5 | 304 / 309 | |
| `emit_host_tooltip` | 6 | 272 | |
| `emit_host_table` | 3 | 272 | |

  The 16 `emit_host_*` families total **7,549 LOC**. React and Qt inline the same logic inside
  `emit_jsx_tree`/`emit_qml_tree`.
- **Shared semantics re-implemented per backend:**
  - layout-prop lookup helpers
  - slot/emit name mangling plus `UnsafeSlotName`/`UnsafeEmitName` checks (8 copies)
  - `on`-prefix stripping (7)
  - URI scheme policy (2 incompatible variants)
  - `For`/`If`/`Else` scoping
  - payload construction for events inside `For` (the `host_button_inside_indexed_for_dispatches_index_payload` test exists in 7 crates)
  - style-part maps (`build_part_style_map` ×8)
  - per-edge borders, typography (`has_native_font_size` ×7), drop reporting (`dropped_style_properties` ×5, with 4 different signatures)

## 4. Primitive and style capability matrix

- **Primitive roster.** It is `const PRIMITIVES` in `moslayout-compiler/src/lib.rs:109-221`: 38 tags, private,
  `#[allow(dead_code)]`. Emitters hard-code their own `match node.tag.as_str()` arms. No exhaustiveness check ties
  the two together.
- **Observed support** (harness, plus `"Tag"` literal counts per crate):
  - `HostSwitch`: 0 of 8 backends. It errors on all 8 (`cases/o_sw.txt`). The artifact builder still lists it as
    `primitive.switch-unimplemented` (`artifact-builder lib.rs:3146`).
  - `HostProgressRing`: compose, flutter, qt, xaml only. No html/react/wc/swiftui literal.
  - `Path`: xaml, qt, flutter, compose; `arc` is unimplemented everywhere.
  - `HostButton` children: kept by html+xaml only (verified with marker text).
  - `HostNavigationSplit`: Qt/Flutter collapse is static (`interaction.navigation-split-collapse-static`).
- **Where support is declared.** There is no machine-readable matrix. The only aggregate is
  `collect_native_degradations` + `ignored_native_property` + `host_button_drops_children` in the artifact builder:
  Rust `match` arms with booleans per backend, calling emitter predicates such as
  `mosaic_emit_qt::pipeline::host_table_has_native_semantics`.
  - Each new lowering PR must edit **two** crates in lock-step (the comments at `:3127-3137` describe exactly that
    process).
  - Degradation codes (`primitive.*-unimplemented`, `composition.button-children-unimplemented`, `style.property-dropped`, …) are strings. There is no registry or schema.
- **Gating.**
  - `degradations` sets `native_complete=false`; `--profile native-complete` refuses.
  - `style_degradations` is explicitly "recorded, not gating".
  - `behavior_degradations` are non-gating.
  - The style ratchet applies only to TaskApp in 5 native lanes (272 drops allowed today).
  - Web backends: no style-drop reporting at all (`_ => {}` at artifact-builder `:2931`).
- **Drop reporting is itself inconsistent.** UI84 records that Qt and Flutter needed a thread-local "style read
  recorder" (instrumented re-emit) while the others use a static `match`. Two mechanisms, four signatures.
  - XAML gives a wrong reason for a *non-inset* box-shadow ("an inset box-shadow is a shape-cutout drawing hack…").
  - Flutter and Qt return an empty drop list when emission fails (`qt pipeline.rs:2037`, `flutter :3235`): a silent zero.

### 4.1 Same style, different drops (harness `cases/St.*`)

| backend | dropped |
|---|---|
| swiftui | box-shadow cursor flex-wrap justify-content letter-spacing overflow text-overflow white-space |
| qt | box-shadow cursor flex-wrap justify-content letter-spacing overflow text-overflow white-space |
| flutter | box-shadow cursor justify-content letter-spacing **min-height** overflow text-overflow white-space |
| compose | box-shadow cursor overflow text-overflow white-space |
| xaml | box-shadow cursor flex-wrap overflow text-overflow white-space |
| react/wc/html | not reported |

The same harness also showed React emitting `{ direction: "column", gap: 12, ... }` as an inline **CSS** style
(`outs/Counter.react.txt`): the layout prop `direction` leaks into CSS `direction`, which only takes ltr/rtl.

## 5. Escaping and injection

Each backend has its own escapers:
- react: `escape_for_js_string_literal`, `js_string_literal`, `can_use_jsx_quoted_attr`
- wc: `escape_js_string`, `escape_html_text` (template-literal aware), `escape_html_attribute`
- html: `escape_html_text/attr`, `escape_mustache_braces`
- swiftui: `escape_swift_string`
- qt: `escape_qml_string`, `escape_cpp_string` (octal/UCN; a past C++ line-splice injection, #15428)
- flutter/compose: `escape_dart_string`/`escape_kotlin_string` + `escape_interpolation_in_expr`
- xaml: `escape_xml_attr`, `escape_xaml_attr` (`{}` prefix for a leading `{`, the past bug), `escape_style_attr`, `escape_csharp_string`

None is shared, none is property-tested, and they were hardened one bug at a time (CR, C++ splice, `$`, `{`).

Harness results with hostile literals (`cases/out_inj.txt`). Literal text with
`" \ ${x} $y \(z) {Binding} </script> <b>&amp; \`t\` {{m}}` was escaped correctly in react, wc, swiftui, qt (with
`textFormat: Text.PlainText`), flutter, compose and xaml (`{}{x:Bind Evil}`). The failures:
- **HTML:** `{{m}}` and `{{{title}}}` pass through. See finding 1 (XSS through the triple-mustache runtime path).
- **XAML:** a raw newline is kept inside the attribute, so XML normalises it to a space and the text renders differently.
- **All 8 backends:** a raw control character (U+0001) is copied into the output. That makes the XAML invalid XML and
  is an unvalidated build hazard elsewhere.
- **Expressions:** `Expr` text is pasted verbatim into react, wc, swiftui, qt, flutter and compose code.
  - String literals inside it keep their source escapes, which stay safe for the quote characters tested.
  - Identifiers are not scope-checked: `window . location . href` becomes live JS/QML.
  - `slot : x` inside an expression produces uncompilable code.
  - Calls cannot be parsed, which bounds the damage. XAML alone lowers expressions to typed C# with a real
    tokenizer/parser and rejects unsupported forms.
- **URL policy split:** see finding 6.

Identifier safety (slot/emit names) is checked in all 8 crates (`validate_safe_identifier`/`is_safe_*`), always as
a separate copy.

## 6. Evidence ladder

### 6.1 Unit tests (E1)

| crate | `#[test]` | `.contains(` | `assert_eq!` |
|---|---|---|---|
| compose | 235 | 565 | 93 |
| flutter | 293 | 628 | 150 |
| html | 172 | 322 | 30 |
| paint | 33 | 12 | 23 |
| qt | 310 | 752 | 148 |
| react | 261 | 428 | 51 |
| swiftui | 283 | 572 | 122 |
| wc | 158 | 276 | 46 |
| xaml | 411 | 990 | 219 |

Tests mostly assert that a substring is present or absent in the generated source. There are no whole-file golden
snapshots: the only `include_str!`s are fixture sources and runtime helper files. No coverage threshold appears in any
emitter BUILD (each is just `cargo test -p …`). mosaic-ir-to-layout has `--test-coverage-lines=80`.

### 6.2 Test purity

Some tests live inside unit modules but reach the host:
- swiftui `pipeline.rs:9277-9289` runs `xcrun swiftc -typecheck` under `temp_dir`.
- xaml `:28883-29218` runs `dotnet` probes.
- flutter `tests/flutter_dialog_host.rs` runs `flutter`, skipped unless `MOSAIC_REQUIRE_FLUTTER`.
- html/wc/flutter typography tests write files when `MOSAIC_*_OUTPUT` is set.

These probes **skip silently** when the toolchain is absent, so a local `cargo test` pass does not mean they ran.
That is a VER E1 purity and fail-loud issue.

### 6.3 Real-platform evidence (E6) — CI exists and is substantial

`ci.yml` job `mosaic-linux-runtime` (`:2946`) does the following for Qt, Flutter and Compose:
- runs `mosaic-compile pkg … --emit-project --profile native-complete` on mosaic-app-conformance, TaskApp, Journal,
  Engram, the toolkit, rating-controls and per-emitter fixtures
- builds the result (`flutter build linux`, Qt cmake, Gradle)
- runs widget/QtQuickTest/compose tests
- runs `taskapp_native_control_contract.py`
- builds Android APKs and launches them on an emulator (UI89)

SwiftUI runs on macOS and iOS in the `build` job (`:6121-6622`, `--ios-ui-test`). XAML runs on Windows (`:6693-6934`).
All of these are gated by `detect` acceptance probes (`mosaic_*_runtime_ci_acceptance.py`), so they run only when the
probe says so.

**The web backends (react, webcomponent, html) have no CI step that compiles or renders generated output.** No `tsc`
or browser test was found for `--backend react|webcomponent|html` in the workflows. mosaicbook and deploy-mosaic-docs
build mosaic-compile for the docs site only.

### 6.4 Higher rungs

- **E3/E4:** no proptest or quickcheck, no in-repo property engine usage, no fuzz targets, no `.warrant` files. All
  verified absent by grep across these crates.
- **Bounds:** there is no recursion-depth guard in the emitters. The parser bounds its rule depth at 100
  (`moslayout-compiler/src/lib.rs:752`), but `from_pipeline` is public and takes any `LayoutDef` (serde-deserialisable),
  and the resolver inlines component references before emission. The emitters therefore assume a bounded tree they
  never check.
- **Conformance:** there is no cross-backend corpus asserting equivalent rendering. `mosaic-app-conformance` is one
  Counter component used for runtime round-trips. The per-backend `conformance/typography` dirs (compose, qt) and the
  flutter `dialog-host` are single-backend.

## 7. Capabilities, unsafe, global state

- Every emitter has `required_capabilities.json` with `"capabilities": []` and justification text. A non-test grep
  for `std::fs|env|process|net|time|println|thread|extern "C"` finds nothing in production code. The tests do use
  them (§6.2).
- **paint:** `[]` is true crate-locally, but the crate depends on `barcode-2d` → `paint-vm-skia`/`paint-vm-cairo`
  (`cairo-rs`). A raster backend with native FFI is therefore linked into `mosaic-compile`, and mosaicbook,
  deploy-mosaic-docs and deploy-task-app all install cairo for it. Depending on `barcode-2d` for PNG output is also a
  sideways layering dependency.
- **`unsafe`:** react `pipeline.rs:864,874` dereferences `*const LayoutNode`, collected to identify dialog/checkbox
  nodes. It is avoidable with indices or `&'a` refs. SAFETY comments are present.
- **Global mutable state in library code:**
  - qt thread-locals `STYLE_READS`/`PART_PROPS` (`:1843-1958`)
  - flutter `STYLE_READS`/`STYLED_NODES` (`:3053`)
  - html `DIALOG_ID_COUNTER` (`:136`)
  - swiftui/xaml test-only `AtomicU64`

  The recorder design arms global instrumentation around a re-emit. A `debug_assert` guards against nesting.
- **Monkey patching:** no `mock`/patch patterns were found in these crates.

## 8. mosaic-ir-to-layout (TS)

- 746-LOC `converter.ts` with 64 tests and an 80% line-coverage threshold (node test runner). Capabilities `[]`; no
  host APIs found.
- Unknown tags silently become an empty container `{ext: {_unknownTag}}` (`converter.ts:661-662`). Unknown slots
  become `""` (`:211`). No depth bound.
- It consumes the legacy `MosaicIR` and has no consumer: it is orphaned. It should be deleted or rebased onto the
  three-IR pipeline.

## 9. Platform coupling of generated code (owner requirement)

### 9.1 Does generated source call platform APIs directly?

Yes, for every backend. The views are written directly against the toolkit. The only swappable seams are the
**event/state boundary**: props in, plus a `dispatch(event)` callback or an event union out. The app shells also add a
host bridge object.

Counts of platform-API string literals in each emitter's production templates (`.../a2/nt_*.rs`):
- **react:** JSX intrinsic DOM elements. `showModal` 4, `document.` 4, `window.` 4, `useRef`/`useEffect` for dialogs.
  Over 6 harness fixtures: 54 DOM-element/React-hook hits against 13 `dispatch` references.
- **webcomponent:** `innerHTML` 22, `showModal` 10, `customElements` 8, `addEventListener` 7, `window.` 7. It extends
  `HTMLElement` and writes `this.shadowRoot.innerHTML = \`…\``.
- **html:** `querySelector` 14, `addEventListener` 12, `document.` 11, `window.` 9, `innerHTML` 5. `main.js` re-renders
  through `root.innerHTML`.
- **swiftui:** `VStack` 41, `HStack` 38, `Button` 36, `.accessibility*` 36, `TextField` 25. The in-file helpers
  (`_mosaicText`, `_mosaicButton`, `_MosaicSlider`) are private wrappers inside the generated file, not a swappable
  layer.
  - The host is found by **reflective global lookup**, `NSClassFromString("App.MosaicHost")`
    (`swiftui pipeline.rs:886-1080`).
  - It falls back to `print(...)` when no bridge is found.
  - This conflicts with CLAUDE.md rule 16 (no service locators).
- **compose:** `Row` 148, `semantics` 101, `Box` 67, `Column` 66, `Button` 30. Generated files carry up to ~60
  `import androidx.compose.*` lines (367 imports over 6 fixtures).
- **flutter:** `Row` 101, `Column` 92, `Container` 46, `TextField` 41, `Semantics` 22. `import 'package:flutter/material.dart'`.
- **qt:** `Button` 71, `Accessible` 59, `ColumnLayout` 44, `RowLayout` 43. The host is a QML context property
  `mosaicHost`, injected by the generated `main.cpp` (`qt pipeline.rs:899,932,1134`). It is injectable in principle
  through `QQmlContext`.
- **xaml:** `Grid` 138, `Button` 105, `TextBlock` 36, `StackPanel` 34, `MosaicHost` 46. The code-behind binds to a
  `MosaicHost` and dispatches through a `Dispatch` event.

The UI33 "strict-Flux" TypeScript runtimes (`mosaic-flux-react/html/webcomponent`: `MosaicStore`, DOM `bind*`
helpers, jsdom tests) are **not targeted by any Rust emitter**. There are 0 references in emitter source apart from one
comment in compose `lib.rs`.

### 9.2 Is generated output ever rendered against a fake host?

No.
- **Rust tests:** string inspection only.
- **CI:** generated code runs on the real framework, either headless (`flutter test` widget tests, QtQuickTest
  `tst_*.qml`, Compose UI tests, dotnet probes) or on a real device or emulator (Android, iOS Simulator, macOS,
  Windows).
- These do use a real-but-test host for the *state engine* (mosaic-app-runtime through bindings, plus
  `MOSAIC_APP_STATE_PATH`), and Flutter widget tests can pump with a fake dispatch. But the *toolkit* is always real.
- Hostile inputs and faults cannot be injected below the toolkit (focus loss, a11y tree, IME, drag cancellation,
  layout overflow).

### 9.3 What emitters should target instead

Define, per platform family, a thin **Mosaic host-widget interface** (a "kernel ABI"): one operation set per kernel
primitive plus layout/style/a11y/event primitives. For example `mount(kind, props) -> NodeId`, `setProp`,
`insertChild`, `on(event)`, `focus`, `announce`, plus capability queries.

Generated components then call only that interface, implemented two ways:
- (a) a **production adapter** per toolkit: DOM, SwiftUI, Compose, Flutter, QML, WinUI. It is hand-written and small,
  verified once per primitive by E6 tests.
- (b) a **simulated host**: a pure in-memory widget tree with fault injection (rejected focus, a11y query, resize,
  hostile text and IME events, dropped drag). Generated code from every backend can then be unit-tested headlessly
  and *compared across backends* on the same conformance corpus.

For declarative toolkits (SwiftUI, Compose, Flutter) the practical shape is a generated `MosaicKit` protocol, interface
or abstract class with one method per kernel primitive (`hostButton(label:, selected:, onPress:) -> View`). The
generated view composes only `MosaicKit` calls. A `NativeKit` maps them to the toolkit and a `RecordingKit` produces an
inspectable tree.

**Closest today:**
- **XAML and Qt** already route state and events through an injected host object (`MosaicHost` / `mosaicHost`), and
  XAML has a real typed expression lowerer. The widget layer is still direct.
- **SwiftUI** already wraps several primitives in generated helpers (`_mosaicText`, `_mosaicButton`, `_MosaicSlider`,
  …). Promoting those helpers to an injected protocol is the smallest step to a swappable kit, but the reflective
  `NSClassFromString` locator must be replaced by injection.
- **The web backends** would use the existing flux-DOM `bind*` layer, behind a `HostDom` interface with a jsdom-free
  fake.
- **The legacy paint backend** is the only one whose output (`PaintScene`) is already toolkit-independent and
  inspectable headlessly.

## 10. Proposed building-block decomposition (leaf first)

Each block carries:
- a spec section
- a small public contract
- a `required_capabilities.json` of `[]`
- E1 examples
- E3 claims through the property engine
- E4 fuzz on the input shape
- depth and size bounds
- typed diagnostics with source spans

The blocks, leaf first:

1. **`mosaic-kernel-roster`** — the public, exhaustive enum of kernel primitives and their prop schemas (types,
   required/optional, which values are literal and which are identifiers). It replaces the private `PRIMITIVES` and
   `is_keyword_literal`.
   - Claim: every compiler-accepted tag is a roster variant.
   - Emitters must `match` exhaustively, which would have caught HostSwitch.
2. **`mosaic-expr`** — a typed expression AST, parser and scope checker. It replaces `Expr(String)` and the 8
   re-parsers.
   - Claims: parse∘print round-trips; every identifier resolves to a slot or a `For` binding; the depth bound is enforced.
   - Fuzz: arbitrary token streams.
3. **`mosaic-target-escape-{js,jsx,html,mustache,xml-xaml,csharp,swift,kotlin,dart,qml,cpp}`** — one tiny escaper per
   target lexical context.
   - Claims, against each target's real lexer as an oracle: `decode(escape(s)) == s`, and the escaped form never
     closes its context. A raw control character is a typed error or is escaped.
   - The shared hostile-string corpus seeds the fuzzers.
4. **`mosaic-naming`** — kebab/camel/Pascal mangling, `on`-prefix stripping and reserved/unsafe identifier policy per
   target, through one table. The claims: injective and collision-free.
5. **`mosaic-url-policy`** — one href policy (allowlist, relative-URL rule) used by all backends.
6. **`mosaic-lowering-core`** (target-agnostic) — validates and normalises the triple into a **resolved semantic tree**:
   - typed primitives, resolved slots/emits, `For`/`If` scopes, event payload shapes
   - parts merged with styles, `ComponentNameMismatch`
   - an explicit `Degradation` list computed from a **capability matrix input**
   - spans on every node

   The claims: total over valid input; never silently drops (each input prop is either consumed or listed as a drop).
7. **`mosaic-backend-capabilities`** — a machine-readable matrix (JSON or TOML plus a generated Rust table) of
   backend × primitive × prop/style property → {native, emulated, dropped(code, reason)}, with a stable code
   registry.
   - It replaces the artifact builder's hand-written arms and the TaskApp ratchet.
   - The gate, for every app and every backend (web included): new drops fail and the counts only shrink.
8. **`mosaic-emit-contract`** — the `MosaicEmitter` trait from UI16 §2: input = the resolved tree from block 6;
   output = files + degradations + diagnostics; one shared error type.
9. **Per-backend printers**, `mosaic-emit-<target>` — thin: resolved tree → target source against the **MosaicKit
   interface** (§9.3). No parsing, no policy, no escaping of their own (they call block 3).
   - Split each into `component printer` / `project scaffold` / `runtime-shell templates` crates.
   - Target ≤2k prod LOC per crate and ≤150 LOC per function.
10. **`MosaicKit` adapters, plus `mosaic-sim-host`** — production adapter per toolkit, simulated host with fault
    injection.
11. **`mosaic-backend-conformance`** — one shared corpus of `.mil/.mll/.msl` triples, including hostile cases (these
    harness cases: `{{{x}}}`, `\n`, U+0001, `slot:` in an expression, `/relative` href, HostButton children,
    HostSwitch).
    - Each case carries the expected *semantic* tree.
    - Every backend is checked against `mosaic-sim-host` (E1/E3), and a subset on the real platforms (E6).

**Verification order:**
1. blocks 1 → 3 → 4 → 5 → 2 (pure leaves; property and fuzz first)
2. block 7 (the matrix), then block 6 (the core, checked against the matrix)
3. block 8
4. block 10's sim host
5. block 11's corpus against the sim host
6. migrate one backend at a time to block 9 thin printers: XAML first (it already has typed expression lowering and an
   injected host), then Qt, SwiftUI, Compose, Flutter, the web backends last
7. finally delete the legacy single-file renderers, `mosaic-ir-to-layout`, and the artifact builder's duplicated
   degradation arms

## Appendix — commands and artefacts

- Function, LOC and duplication scripts: `/tmp/claude-0/s/343238912769/scratchpad/a2/{fns.py,dup.py,nontest2.py,hostapi.py}`; data in `fns.json`.
- Production-only sources: `/tmp/claude-0/s/343238912769/scratchpad/a2/nt_<crate>.rs`.
- Harness: `/tmp/claude-0/s/343238912769/scratchpad/a2/harness` (binary `.../a2/target/debug/a2-harness <dir> <Name> [backend|drops]`).
- Hostile cases and outputs: `/tmp/claude-0/s/343238912769/scratchpad/a2/cases/` (`Inj`, `Xss`, `Ex`, `Ex2`, `Sw`, `St`, `Lk`, `Nl`).
- Fixture outputs for the coupling counts: `/tmp/claude-0/s/343238912769/scratchpad/a2/outs/`.
- Test runs: react 261+1, webcomponent 149+6+3+1, html 168+3+1+2, qt 308+2. All pass.
