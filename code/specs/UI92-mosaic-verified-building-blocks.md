# UI92 — Mosaic as Verified Building Blocks: a VER audit and a recast plan

**Status:** Draft for owner review, 2026-12-21; status revised 2026-12-25.
Nothing of the recast plan is implemented, except that the `DomPort` of §7.2
now has a contract and test fakes ([BR04](BR04-repo-owned-dom.md) B1,
`typescript/dom-port`). Decisions in §10 are open.
**Tracked by:** [#22260](https://github.com/adhithyan15/coding-adventures/issues/22260)
(Mosaic backlog) and the issues this spec names.
**Builds on:** [VER00](VER00-verified-shipping-program.md) (evidence ladder,
simulated host, capabilities), [VER27](VER27-layered-validation-roadmap.md)
§4.13 (each layer verified on its own), [VER29](VER29-layer-contract-linking.md)
(upper layers assume lower contracts by id), [VER31](VER31-tiered-release-standard.md)
(computed release tiers), [mosaic-component-program-v1](mosaic-component-program-v1.md)
(leaf-to-root components), [UI38](UI38-mosaic-native-application-runtime.md)
(native runtime), [UI16](UI16-mosaic-compiler-pipeline.md),
[UI90](UI90-mosstyle-platform-neutral.md).
**Extends:** the component program's per-component definition of done (§7 of
that spec) with the VER rungs (§6 here).
**Evidence:** five audit reports in
[`data/ui92-audit/`](data/ui92-audit/), summarised in §3.

---

## 1. Why this exists

Mosaic was built before the Verified Shipping Program existed. It grew fast and
it works: one source tree compiles to nine backends and runs six products. But
it was never held to VER00's rules, and the owner set three goals for it on
2026-12-21:

1. **Building blocks.** Recast every part of Mosaic (compiler stages, code
   generators, runtimes and UI components) as small blocks, each verified on
   its own. Larger UIs are then built only from blocks that already work, leaf
   to root.
2. **No direct platform dependency.** No Mosaic code depends directly on a
   platform: the DOM, SwiftUI, Jetpack Compose, Flutter, Qt, WinUI or the host
   OS. Each platform sits behind a thin wrapper that is injected.
3. **Everything unit tested, including against hostile input.** Because
   everything goes through wrappers, every block can be tested against a
   simulated host, and hostile inputs and faults can be injected at every
   seam.

These are VER00 §6 (the simulated host) and VER27 §4.13 (layered, independent
verification) applied to a UI stack. This spec records what the audit found
(§3), turns the goals into rules (§4), lays out the block ladder (§5), defines
when a block is done (§6), designs the platform wrappers (§7), and orders the
work (§9).

## 2. How the audit was done

On 2026-12-21, against `origin/main` at `aade1bf9c6`, five audits ran in
parallel. Each covered one layer and applied the same checklist: contract,
size and cohesion, layering, the evidence ladder, capabilities, robustness
against hostile input, monkey patching, the error model, and documentation
hygiene.

| Audit | Scope | What was run |
|---|---|---|
| A1 compiler core | lexer/parser/analyzer/VM, `mosmodel`/`moslayout`/`mosstyle` compilers, manifest, resolver, artifact builder, `mosaic-compile` | every suite; 20,000-input mutation fuzzing per front end; depth and blow-up probes; the Rust capability analyzer on each crate |
| A2 emitters | the 8 `mosaic-emit-*` crates, `mosaic-ir-to-layout` | a harness linking the real compilers to all 8 emitters, fed hostile cases; the react, webcomponent, html and qt suites |
| A3 runtimes | `mosaic-app-*`, the 8 flux libraries, the 6 product app crates | the runtime, ABI, conformance, bindings, app and iOS suites |
| A4 components | `code/packages/mosaic/*`, the apps, MosaicBook, gate scripts | `mosaicbook --check`; defects injected into scratch copies to test each gate |
| A5 ports and CI | 78 non-Rust Mosaic packages, every Mosaic workflow, repo-rule compliance | the Python, Ruby and Perl ports and the grammar regeneration, against shared probes |

**Verification of the findings.** The two most serious findings, the HTML
injection (#22266) and the missing resolver budget (#22272), were reproduced or
confirmed in the code by the author of this spec. So were the BUILD that runs
no tests, the grammar check's scope, the unhandled `HostSwitch`, the
MosaicBook path filter, and the skip-as-pass sites. Each issue states how its
evidence was checked. **Not run:** the Go, TypeScript, Swift, Dart, Haskell,
Lua, .NET and JVM ports; real-toolchain compilation of the hostile outputs;
Windows-only paths.

## 3. What the audit found

### 3.1 Two Mosaics share one name

- **System A:** the original `.mosaic` language (UI00/UI01): lexer, parser,
  analyzer, VM. It has 4 Rust crates and ports in 13 languages, about 78
  packages in all. The repository contains **one** `.mosaic` file, a
  benchmark input.
- **System B:** the live product, `.mil`, `.mll` and `.msl` (122, 128 and 189
  files), compiled only by the Rust `mosmodel`, `moslayout` and `mosstyle`
  compilers, then the resolver, the artifact builder and the emitters.

Nothing in the repository consumes the System A ports. Eight of them (C#, F#,
Java, Kotlin) are stubs whose only function is `Ping()`. The shared grammar
has drifted, so the Rust System A parser rejects UI00's own example
`align: center.x;` (#22287), and no shared conformance corpus exists. The same
input gives different results per port: one rejects nesting past 170 levels,
another accepts 20,000; some report the error position, others always `1:1`.

### 3.2 Findings by severity

| # | Sev. | Finding | Issue |
|---|---|---|---|
| 1 | High | HTML backend: a string literal containing `{{{slot}}}` injects that slot as raw HTML (XSS) | [#22266](https://github.com/adhithyan15/coding-adventures/issues/22266) |
| 2 | High | Resolver has no composed depth or node budget: a hostile dependency aborts the compiler (stack overflow at about 8,000 levels) or blows up exponentially (21 files of about 60 bytes produce 2.1 M nodes in 50 s) | [#22272](https://github.com/adhithyan15/coding-adventures/issues/22272) |
| 3 | High | Expressions are `Expr(String)`, pasted verbatim into code on 7 of 8 backends: valid source emits uncompilable code, and free identifiers such as `window.location.href` become live code | [#22273](https://github.com/adhithyan15/coding-adventures/issues/22273) |
| 4 | High | The new capability manifests fail the repo's own analyzer on 9 of 13 crates, and CI never runs it | [#22274](https://github.com/adhithyan15/coding-adventures/issues/22274) |
| 5 | High | Host acceptance tests pass when the toolchain is missing (skip counted as pass) | [#22276](https://github.com/adhithyan15/coding-adventures/issues/22276) |
| 6 | High | Gates miss whole defect classes: unknown kernel props, misspelled call-site bindings and unknown style properties are all silently accepted | [#22278](https://github.com/adhithyan15/coding-adventures/issues/22278) |
| 7 | High | MosaicBook `--check` compiles the light theme only, checks only that output compiles, has a path filter that misses the compilers, and is not required | [#22279](https://github.com/adhithyan15/coding-adventures/issues/22279) |
| 8 | High (architecture) | Library crates hold ambient filesystem authority with `"*"` grants; package search walks every ancestor directory up to `/`; the first matching directory wins | §5 B3 |
| 9 | High (architecture) | `mosaic-package-artifact-builder` is one 25,922-line `lib.rs` with about 13 responsibilities. It uses 81 internal symbols of the emitters ("reaching around", VER27 §4.13 rule (b)) | §5 B3–B5 |
| 10 | High (architecture) | No shared lowering layer: the `MosaicEmitter` trait in UI16 §2 was never built. 102 functions are repeated in 3 or more emitters (16,427 LOC) and 79 bodies are identical. Native `pipeline.rs` files are 9.8k–15.5k production LOC | §5 B4 |
| 11 | High (architecture) | Host logic is written by hand six times (2,200–3,700 lines per platform template) with no shared test vectors; coverage already differs between hosts | §5 R1 |
| 12 | High (product) | Products bypass the component layer: 251 raw `Host*` uses against 22 component mounts. 34 of 61 package components reach no product; the token-based `std-*` layer has no consumers | §5 C |
| 13 | Med | `HostSwitch` is accepted by the compiler and rejected by all 8 emitters; the two kernel-primitive lists disagree | [#22280](https://github.com/adhithyan15/coding-adventures/issues/22280) |
| 14 | Med | Backends diverge on the same input: two href policies, newline handling, control characters that invalidate XAML | [#22281](https://github.com/adhithyan15/coding-adventures/issues/22281) |
| 15 | Med | Stages pass JSON text; malformed JSON is treated as an empty set, which disables validation | [#22282](https://github.com/adhithyan15/coding-adventures/issues/22282) |
| 16 | Med | Apps read the wall clock directly instead of using the UI38 `time` effect; manifests understate it | [#22283](https://github.com/adhithyan15/coding-adventures/issues/22283) |
| 17 | Med | Native hosts load the app library from an environment variable, and Qt falls back to the system search path | [#22284](https://github.com/adhithyan15/coding-adventures/issues/22284) |
| 18 | Med | C ABI `unsafe` code has no `SAFETY:` comments and no Miri run; the wasm bridge has no panic containment and unbounded buffers | [#22285](https://github.com/adhithyan15/coding-adventures/issues/22285) |
| 19 | Med | `mosaic-compile`'s 34 tests never run | [#22275](https://github.com/adhithyan15/coding-adventures/issues/22275) |
| 20 | Med | Monkey patching in production code; generated hosts are found through a global or by reflection | [#22286](https://github.com/adhithyan15/coding-adventures/issues/22286) |
| 21 | Med | Composition by containment barely exists: 1 `node` slot in the corpus, interfaces are stringly typed (734 `text` slots, parallel lists read by index), and several declared slots do nothing | §5 C, §10 |
| 22 | Low | System A: `analyze()` panics although it returns `Result`, the grammar has drifted, and the grammar check skips it | [#22287](https://github.com/adhithyan15/coding-adventures/issues/22287) |

### 3.3 The evidence ladder today

| Rung (VER00 §3) | Compiler (14 crates) | Emitters (8) | Runtimes and apps | Components (61) |
|---|---|---|---|---|
| E0 capabilities | manifests present, analyzer fails on 9 | `[]` claims; paint links native code transitively | most apps and all flux libraries have no manifest | none |
| E1 unit | yes, about 1,000 tests | about 2,400, mostly substring checks | yes | 3–44 per package |
| E2 integration | — | — | per-host programs | — |
| E3 property | 0 | 0 | 0 | 0 |
| E4 fuzz | 0 (the audit's own probes found the panics) | 0 | 0 | 0 |
| E5 proof | 0 `.warrant` | 0 | 0 | 0 |
| E6 real platform | n/a | strong for Qt, Flutter, Compose, SwiftUI, XAML; generated web output never compiled | app-level UI tests | none per component |
| Golden corpus | none | none | none | 48 of 61 components have only an empty story |

### 3.4 What is solid

The audit is not only bad news, and the recast should keep these:

- The System B front ends and the manifest parser had **0 panics** in 20,000
  to 30,000 fuzz inputs each, scale linearly, and have measured depth guards.
  Their IR types are serialisable.
- The resolver detects cycles and symlink escapes. SafeX07 matches the code.
- The Rust runtime core (`mosaic-app-runtime`) is one small, well-tested state
  machine, and it **uses no platform crates at all**. Neither do the six app
  crates.
- There is no `unsafe` code in the compiler and no monkey patching.
- Real-platform CI (E6) exists for every native backend.
- XAML lowers expressions through a typed parser, and both Qt and XAML inject
  their host object. Those are the patterns to generalise.

## 4. Rules of the recast

Each rule names the finding it answers. Each rule rules something out.

| # | Rule | Rules out | Answers |
|---|---|---|---|
| R1 | **Every block has a written contract**, checked by a machine. Rust blocks state theirs in a `.warrant` file (VER04) that claims **behaviour**, not only input validation. Components state theirs in the typed interface of §6.2. | Contracts that exist only in prose; Warrant documents that prove only validators | 3.3 |
| R2 | **No direct platform dependency.** Mosaic code reaches a platform only through a port (§7): a narrow interface injected at the application boundary. Only adapters touch the platform, and adapters are thin. | Generated views calling the toolkit directly; hosts found by reflection or globals; a library that opens files itself | 8, 11, 20 |
| R3 | **Every port has a simulated implementation with fault plans** (VER00 §6). Unit tests run against it, and hostile inputs and faults are injected through it. | A unit test that needs a real browser, emulator or toolkit | 5, 11 |
| R4 | **Budgets everywhere.** One `Budget` type bounds bytes, depth, node count, composed depth and size, and package count at every stage. Exceeding it is a typed diagnostic, never a crash. | Unbounded recursion or expansion reachable from source or packages | 2 |
| R5 | **Typed, serialisable stage contracts.** Stages pass typed values; expressions are an AST; style values are typed (UI90 §3.5). Each stage has a golden corpus. | `Expr(String)`, JSON text between stages, silent empty sets | 3, 15 |
| R6 | **Capabilities are injected and audited.** Libraries hold no ambient authority. Every manifest passes the analyzer in CI, and every test program runs in the VER08b jail. | `"*"` grants; manifests that nothing checks | 4, 8 |
| R7 | **Fail closed.** A check that did not run reports `not-live`, never `pass`. A missing toolchain fails CI wherever the lane is meant to run. Every gate has a negative control that must fail. | Skip counted as pass; gates that pass on empty input | 5, 6, 7 |
| R8 | **No reaching around.** An upper block uses a lower one only through its contract, and names the assumption by contract id (VER29). | The artifact builder using 81 emitter internals | 9 |
| R9 | **One implementation per concern.** One kernel roster, one capability matrix, one escaper per target context, one URL policy, one host core, one component library. | Six hand-copied hosts; two primitive lists; two URL policies; toolkit next to std | 10, 11, 13, 14 |
| R10 | **Small blocks.** For new code: at most 2,000 lines per file and 150 per function, with existing code held by a shrink-only ratchet (§10, D8). | 25,922-line files, 741-line functions | 9, 10 |
| R11 | **Every finding follows VER27 P12:** an issue, a test that fails before the fix, the fix, a claim that pins it, and a lesson. | Fixes nothing pins | all |

## 5. The block ladder

Levels run from leaf to root. A block may depend only on blocks below it, and
only through their contracts (R8). Each row is a block or a family of blocks,
with the contract it must state and the evidence it must carry beyond E1.

```
                         C5 apps ── C4 screens
                                │
          C3 organisms ── C2 molecules ── C1 atoms ── C0.5 tokens ── C0 kernel
                                │                                      │
   ┌────────────── compile time ───────────────┐   ┌──── run time ─────┐
   B5 printers, project scaffolds, CLI          │   R1 host core + adapters
   B4 lowering core, capability matrix,         │   R0 wire, protocol,
      escapers, URL policy, emit API            │      effects, ABIs,
   B3 manifest, PackageSource, graph, compose   │      simulated host
   B2 typed IRs, tokens and style values        │
   B1 syntax (mil/mll/msl), expressions         │
   B0 diagnostics, limits, kernel roster ───────┴───────────────────────
```

### 5.1 Compile time

| Block | Contract | Evidence beyond E1 | Replaces or fixes |
|---|---|---|---|
| **B0 `mosaic-diagnostics`** | one `Diagnostic { code, severity, span, message, notes }`; stable codes | golden rendering | three `CompileError` types with no spans; `InternalError` for user typos |
| **B0 `mosaic-limits`** | one `Budget`; every consumer checks it | property: no input within budget exceeds it | 2 |
| **B0 kernel roster** | public, exhaustive primitive enum; a prop, event and state schema per primitive | conformance fixture per prop per primitive | 6, 13 |
| **B1 `mosaic-syntax`** | total parsers for `.mil`, `.mll` and `.msl`: never panic; spans on every node; a grammar-regeneration gate | fuzz; shared accept/reject corpus with expected tree or diagnostic | keeps the strongest existing code |
| **B1 `mosaic-expr`** | expression AST; parse, print, substitute, fold; scope check against declared slots | property: `parse(print(e)) == e`; fuzz; hostile-expression corpus | 3 |
| **B2 typed IRs** | model, layout and style IR as typed values; validation takes typed input; typed style values (UI90) | golden IR for every repo file | 15; UI90 §3.5 |
| **B3 `mosaic-package-manifest`** | pure parse and validate; no I/O | fuzz (already clean); Warrant claims on validation | its one `parse_path` I/O call |
| **B3 `PackageSource` port** | read-only, scoped to declared roots, deterministic order, ambiguity is an error | simulated source with fault plans; jail | 8; `AmbiguousPackage` (publishing-v1) |
| **B3 `mosaic-package-graph`** | one locator producing a serialisable `ResolvedGraph` | property: budgets hold, cycles rejected | 2; the two locators |
| **B3 `mosaic-compose`** | inlining and style merge, producing a serialisable `ComposedComponent` | property: composed size within budget; golden corpus | 2 |
| **B4 capability matrix** | machine-readable support per backend per primitive and style property; a degradation-code registry | any new undeclared drop fails the build, for every app | X-3 (#12022) |
| **B4 escapers** | one per target context: JS, JSX, HTML text and attribute, Mosaic template, XML/XAML, C#, Swift, Kotlin, Dart, QML, C++ | property: output never closes its context, checked with the target's own lexer as the oracle | 1, 14 |
| **B4 naming, URL policy** | identifier mangling; one href policy | shared adversarial corpus | 14 |
| **B4 lowering core** | the composed component becomes a resolved semantic tree in which every authored prop is consumed or recorded as a drop | property: no prop is silently lost | 10 |
| **B4 `mosaic-emit-api`** | the `MosaicEmitter` trait from UI16 §2: input tree in, files and degradations out | — | 10 |
| **B5 printers** | one per backend, printing the selected semantic/layout contract through that backend's primitive/native-pattern adapters (UI96 §7.3–§8); separate from project scaffolding | golden output; "the generated code parses"; per-profile cross-backend behavior corpus on simulated adapters; exact tree checks only for the selected source/variant | 10; god-files |
| **B5 project scaffolds** | one crate per platform, split out of the artifact builder | golden scaffolds | 9 |
| **B5 `mosaic-package-build` and CLI** | writes only through an injected `ArtifactSink`; the CLI is the one capability boundary and embeds its own spec | jail | 9; thread-local write registries; repo-relative spec loading |

### 5.2 Run time

| Block | Contract | Evidence beyond E1 | Replaces or fixes |
|---|---|---|---|
| **R0 `mosaic-wire`** | the envelope schema between core and host, with size and depth limits | golden vectors; decode fuzz | — |
| **R0 `mosaic-protocol`** | today's runtime state machine: sequence, revision, pending awaits, poisoning | model-based property tests; Warrant claims | keeps `mosaic-app-runtime` |
| **R0 `mosaic-effects-std`** | typed effect kinds (files, time, clipboard, timers, storage, lifecycle) and the file-name rules, once | shared vector corpus run by every host | 16; six copies of the file-name rules |
| **R0 ABIs** | C ABI and wasm, same envelope; `SAFETY:` comments; panic containment; memory budget | Miri, ASan, fuzz; shared vectors on both | 18 |
| **R0 `mosaic-sim-host`** | a host that runs the protocol in memory, with fault plans for every port | it is the evidence for everything above it | 11 |
| **R1 `mosaic-host-core`** | the host logic now copied six times, written once in Rust against the ports, exported over the C ABI (decision D4) | runs the shared scenario corpus on the simulated host | 11 |
| **R1 adapters** | one thin adapter per platform per port (§7) | E6 only, one suite per adapter covering every operation | 5, 17 |
| **R1 app cores** | product logic with no exported symbols; time and I/O through effects | property tests over event sequences; hostile payloads | 16; god-files |

### 5.3 Components

These are the component program's levels, kept and extended. A4's report has
the full inventory.

| Level | Blocks | What changes from today |
|---|---|---|
| **C0 kernel** | the `Host*` primitives and layout primitives, from the B0 roster | each primitive gets its own conformance fixtures per prop, and an adapter test on every platform's kit |
| **C0.5 tokens** | `std-foundation`: colour, type, spacing and elevation tokens; `Surface` proven in isolation (#14685) | tokens become the only colour source; hex literals are held by a shrink-only ratchet (toolkit has 426 today) |
| **C1 atoms** | one library, merging toolkit and `std-controls` (D5): Button, Input, Checkbox, Radio, Switch, Slider, ProgressRing, Chip, StatusPill, Icon, … | call-site-scoped styles (#14481) so apps can actually use them |
| **C2 molecules** | one shared `SelectableGroup` under SegmentedControl, Tabs, ButtonGroup, Nav and ListGroup; ValidatedField, Toolbar, Legend | built from C1 only |
| **C3 organisms and containers** | Card with named regions, Modal (absorbing Dialog), Accordion, SplitView, Grid, the converged DraftEditor (#22254) | needs named child regions and records in the language |
| **C4 screens** | a new explicit level, extracted from the `If` branches of today's app roots | apps stop being god components |
| **C5 apps** | navigation, screen mounts and effect wiring only | a shrink-only ratchet on raw `Host*` use where a block exists |

## 6. When a block is done

### 6.1 Code blocks (Rust and the per-language kits)

A block is done when **all** of these hold at its tagged commit. Anything less
is in progress, and the assurance report says so.

- [ ] A contract: a spec section, plus a `.warrant` file with behavioural
      claims for Rust blocks (R1).
- [ ] E1 unit tests run against simulated ports only, inside the unit-tier
      purity cage (VER00 §5).
- [ ] E3 property tests for every claim. E4 fuzz targets for every input that
      can come from source, a package, a host payload or a file.
- [ ] A golden corpus where the block produces an artifact. A cross-language
      corpus where the block has implementations in several languages.
- [ ] A `required_capabilities.json` that passes the analyzer, with the tests
      run in the jail (R6).
- [ ] Budgets on every input (R4). Typed diagnostics with spans.
- [ ] A negative control for every gate the block relies on (R7).
- [ ] Within the size limits (R10), or held by the ratchet.
- [ ] README, CHANGELOG, BUILD that runs the tests, and coverage above the
      repo standard.
- [ ] Upper blocks name its contract ids, not paraphrases (VER29).

### 6.2 Components

The component program's §7 still applies: stories, CI on every backend,
recorded degradations, packaging, demo apps, the docs site. A component is done
when, **in addition**:

- [ ] **Typed contract.** Slots, events and child regions are typed; state
      axes are closed enums. Accessibility is declared: role, the source of the
      accessible name, and the keyboard model. Effects are declared, so an app
      can aggregate its own `required_capabilities.json`. Unknown props and
      bindings are errors (#22278).
- [ ] **Coverage obligations met by stories:** every one-of value, both values
      of every bool, lists that are empty, one, many and long, every `If`
      branch, both themes. A lint reports slots no story covers and slots the
      component never reads.
- [ ] **Headless behaviour tests on the simulated kit:** fixture in, recorded
      primitive tree out; event in, dispatched event out. No platform needed.
- [ ] **Hostile fixtures:** very long text, right-to-left text, control
      characters, template metacharacters (`{{{`), huge lists, missing
      optional data.
- [ ] **Degradations declared** for each backend in the capability matrix,
      not discovered at app build time.
- [ ] **Paint baseline** per story, then native snapshots once adapters exist.
- [ ] Built only from blocks that are themselves done.

Whether components should also state a Warrant document is decision D7.

## 7. Platform wrappers (ports)

### 7.1 The shape

Every platform dependency follows one pattern:

```
 Mosaic code (core, generated code, components)
        │ calls only
        ▼
   Port interface  ◄── defined once per concern, small, typed
        │ implemented by
   ┌────┴─────────────────────────┐
   ▼                              ▼
 Platform adapter            Simulated implementation
 (thin; touches the         (in memory; records calls;
  real toolkit or OS)        replays fault plans)
   │                              │
 verified by E6 tests        used by every unit, property
 on the real platform        and fuzz test above the port
```

Two consequences matter:

- **The code that only a real platform can test shrinks to the adapters.**
  Today it is everything: generated views call the toolkit directly, and A2
  counted 16–148 direct toolkit calls per emitter template. After the recast
  it is the adapters, measured and size-limited. Each adapter is verified once,
  per operation, on its real platform, not again for every component.
- **Hostile input and faults are injected at the port**, below all Mosaic
  logic. That is where they arrive in production too.

### 7.2 The ports

Measured from what Mosaic actually uses today (A2 §platform coupling, A3 §9).

| Port | Operations | Faults the simulation must inject |
|---|---|---|
| **Primitive/native-pattern adapters** (§7.3) | backend-specific operations implementing shared contracts: describe view, apply props, bind declared actions, focus | arbitrary event sequences, including removed nodes, re-entrant events and malformed payloads |
| **`DomPort`** (web adapter substrate) | `createElement`, set text, attribute, class and style, insert, remove, listen, `defineElement`, `attachShadow` | adapter faults; plus a document that throws on any operation |
| **`RuntimeLibrary`** | load (from the bundle only), create, dispatch, complete, snapshot, restore, destroy, free | load failure, panic and poisoned statuses, a slow dispatch |
| **`StateStore`** | read, atomic write, quarantine | disk full, permission denied, torn write, rename failure, a corrupt or huge file |
| **`FileDialogs` / `DocumentPicker`** | open, save, cancel | cancel, a hostile file name, a huge or malformed file |
| **`Clock` / `TimeZone`** | now, monotonic now, the zone | backwards jumps, zone changes, the end of the representable range |
| **`UiThread` / `Scheduler`** | post, post after a delay, assert on the UI thread | reordering, starvation, a call from the wrong thread |
| **`EnvironmentProbe`** | viewport, input modality, colour scheme, reduced motion (UI48) | storms of rapid changes, impossible sizes |
| **`Announcer`** | announce politely or assertively | dropped announcements |
| **`Diagnostics`** | log, metric | sink failure; no output in release |
| **`PackageSource`** (compile time) | list roots, read a manifest, read a file | missing, ambiguous and huge packages; symlink escape |
| **`ArtifactSink`** (compile time) | write a file atomically, declare an export | write failure, a collision |

`DomPort` is defined by [BR04 §5](BR04-repo-owned-dom.md#5-layer-1--the-domport-contract),
which is the one contract that replaces `jsdom` (owner decision, 2026-12-25).
Its row above is a summary; BR04 governs its operations and faults.

There is **no default implementation** of any port. The application boundary
links the adapter explicitly (CLAUDE.md rules 16–18). `BrowserFiles` loses its
`globalThis` default, the SwiftUI host stops being found by reflection, and the
web components stop reading `window.mosaicHost` (#22286).

### 7.3 How generated views use backend adapters

Today each emitter generates idiomatic toolkit code: SwiftUI `VStack`s,
Compose `Row`s, Flutter widgets, QML, XAML. That idiom is why Mosaic emits
real native components, and the recast should keep it. So the recommended shape
(decision D3, option a) changes only **what** the generated code calls:

- Each backend gets injected adapter interfaces implementing shared, scoped
  primitive/native-pattern contracts in that platform's idiom. UI96 §7.3–§8
  does not require one universal `Kit` interface shape. A specific backend may
  use a Swift protocol with an associated view type, a Compose interface in a
  `CompositionLocal`, an abstract Flutter class returning widgets, Qt QML
  components, a XAML factory, or a web adapter over `DomPort`. These are
  backend-local examples, not a shared tree-shape requirement.
- Generated code calls only injected backend adapters. A backend can expose
  layout primitives through its native pattern contract.
- The production adapter maps operations to its selected provider.
- A recording adapter in each language can assert its own selected-source
  structure and event/dispatch behavior.
- **One scenario corpus**, shared across backends, carries per-profile expected
  semantic actions, roles, states, reachability and outcomes. Tree shape/order
  is exact for a selected source/variant where specified; different profiles
  and providers are not required to emit identical trees. That is the
  cross-backend behavior conformance suite.

The alternatives are in §10, D3.

### 7.4 Where hostile input enters, and where it is injected

| Entry point in production | Injected in tests through |
|---|---|
| component source and dependency packages | `PackageSource` simulation; fuzzing of B1–B3 |
| props and fixtures | story fixtures; the hostile-fixture set (§6.2) |
| user events | primitive-specific recording doubles, firing arbitrary contract action sequences |
| host to core messages | `mosaic-wire` fuzzing; the simulated host |
| effect completions (file contents, picker results) | `FileDialogs` and `StateStore` fault plans |
| persisted state | `StateStore` fault plans (corrupt, huge, torn) |
| environment changes | `EnvironmentProbe` storms |
| time | `Clock` fault plans |

## 8. What happens to what exists

| Thing | Recommendation | Decision |
|---|---|---|
| System A (4 Rust crates) and its 78 ports in 13 languages | Freeze and label "legacy, educational". Retire the 8 `Ping()` stubs. Start no new ports until System B has a shared corpus; then port System B, corpus first. | D1 |
| The 8 flux libraries (superseded by UI38, still called canonical in UI33) | Retire. Meanwhile merge the byte-identical html and webcomponent cores. | D2 |
| Six hand-written native hosts | Replace with `mosaic-host-core` plus thin adapters, one platform at a time | D4 |
| `mosaic-pkg-toolkit` and `std-controls` | Merge into one token-driven library | D5 |
| `mosaic-ir-to-layout` (TypeScript, legacy IR, no consumer) | Delete | — |
| `mosaic-driver` (no tests, no consumer) | Delete, or test it and give it a consumer | — |
| `toolkit-xaml-showcase`, `toolkit-multi-demo`, `hello-dialog-xaml` (stale copies with no BUILD) | Delete once per-component demos exist | — |
| `mosaic-emit-win32` (spec only) | Leave as a draft spec | — |
| Markdown backlogs in `task-app/BACKLOG.md` and UI38 §11 (`venture-browser/ACCEPTANCE-BACKLOG.md` was retired on 2026-12-26) | Migrate to GitHub Issues, as `MOSAIC-BACKLOG.md` was | — |

## 9. Order of work

Each phase ends with its blocks done in the sense of §6. Within a phase, the
order is leaf to root.

**Phase 0: fix what is exposed now.** These issues are independent, and none
waits for a decision: #22266, #22272, #22273, #22274, #22275, #22276, #22278,
#22279, #22280, #22281, #22282, then #22283–#22287.

**Phase 1: honest gates and foundations.**
- B0: diagnostics, limits, kernel roster.
- Gates first, each with a negative control: the analyzer in CI, fail-closed
  toolchains, unknown props and bindings as errors, both themes, MosaicBook
  required with its path filter derived from the build graph.
- The raw-`Host*`, hex-colour and size ratchets, so later work cannot regress.

**Phase 2: one vertical pilot.** Before any broad refactor, prove the whole
ladder on one slice (VER27 P7: adoption beats features). The proposed slice
(decision D6) is `HostButton` → toolkit `Button`. It covers:
- the roster entry and the lowering;
- the `Kit` operation on the web (over `DomPort`) and on XAML, the backend A2
  found closest to injected hosts;
- the applicable primitive recording doubles and scenario corpus on both;
- hostile fixtures and Warrant claims for the Rust blocks it touches;
- an E6 adapter test on both platforms.

Its findings adjust this spec before Phase 3.

**Phase 3: front end and IR.** B1 and B2, including `mosaic-expr`, which
properly closes #22273.

**Phase 4: packages.** B3: the `PackageSource` port, the graph and compose. The
artifact builder starts splitting here.

**Phase 5: lowering and printers.** B4, then B5 printers migrated one backend at
a time: XAML, Qt, SwiftUI, Compose, Flutter, then the web backends. After that,
delete the duplicated degradation logic and the legacy renderers.

**Phase 6: runtime.** R0, then R1: the simulated host, then the host core, then
adapters one platform at a time, retiring each hand-written host as its
adapter lands.

**Phase 7: components.** C0 to C5 leaf to root, with the merged library, then
the component program's reference app, then products moved onto blocks under
the ratchets.

**Phase 8: distribution.** Per-component demos, native snapshots, and
publishing at the tier VER31 computes.

Phases 3–4 and Phase 6 are independent of each other and can run in parallel
once Phase 2 is done.

## 10. Decisions for the owner

| # | Issue | Decision | Options | Recommendation |
|---|---|---|---|---|
| D1 | [#22288](https://github.com/adhithyan15/coding-adventures/issues/22288) | System A and its 78 ports | (a) freeze and label legacy, retire stubs; (b) repair, with a shared corpus; (c) delete | (a), because no product uses it |
| D2 | [#22289](https://github.com/adhithyan15/coding-adventures/issues/22289) | The flux libraries | (a) retire; (b) recast as one contract with shared vectors | (a) |
| D3 | [#22290](https://github.com/adhithyan15/coding-adventures/issues/22290) | How generated views reach the platform | (a) generated idiomatic code against a typed `Kit` per platform (§7.3); (b) generated data, interpreted by one fixed renderer per platform; (c) status quo with string snapshots | (a): it keeps native idiom and makes every generated view unit-testable. (b) shrinks adapters further but gives up the generated native code that is Mosaic's premise |
| D4 | [#22291](https://github.com/adhithyan15/coding-adventures/issues/22291) | Host logic | (a) one Rust `mosaic-host-core` over the C ABI with thin adapters; (b) keep native hosts per platform with a shared scenario corpus | (a): one implementation, tested once against the simulated host |
| D5 | [#22292](https://github.com/adhithyan15/coding-adventures/issues/22292) | Two component libraries | (a) merge into one token-driven library; (b) keep both | (a) |
| D6 | [#22293](https://github.com/adhithyan15/coding-adventures/issues/22293) | The pilot slice | `HostButton` → `Button` on web and XAML, or another | the proposed slice |
| D7 | [#22294](https://github.com/adhithyan15/coding-adventures/issues/22294) | Warrant for components | (a) now, with Mosaic as a named adopter (VER27 P7); (b) after the pilot | (b): the typed contract of §6.2 first, Warrant once the pilot shows what claims a component needs |
| D8 | [#22295](https://github.com/adhithyan15/coding-adventures/issues/22295) | Size limits | 2,000 lines per file and 150 per function for new code, shrink-only for existing; or other numbers | as stated |

Each decision issue is labelled `decision-needed` and linked from #22260.

## 11. What this does not claim

- It does not claim the audit is complete. Five audits sampled deeply but not
  exhaustively, and §2 lists what was not run. Each issue says how its
  evidence was checked.
- It does not claim any Mosaic package is verified today, or that any reaches
  a VER31 tier above `Tested`. None has an assurance report.
- It does not schedule the products. #22260's order of work still governs
  product work; this spec governs how the platform underneath is rebuilt.
- It does not delete working software. Every product keeps running from
  `main` while blocks replace what is underneath them, one at a time.
