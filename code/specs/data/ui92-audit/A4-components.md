# A4 — Mosaic component layer audit (packages, apps, MosaicBook, docs, gates)

Auditor scope: `code/packages/mosaic/*` (24 packages, 61 exported components),
`code/programs/mosaic/*` (9 directories, 37 `.mil` components incl. copies),
`code/programs/go/mosaicbook-server`, `code/programs/go/mosaic-docs`,
`code/packages/mosaic/mosaicbook-degradations.json`, the Mosaic gate scripts in
`code/scripts`, and `.github/workflows/{mosaicbook,deploy-mosaic-docs,journal-mosaic-web}.yml`
plus the Mosaic jobs inside `ci.yml`.

Repo state audited: branch `claude/zealous-tesla-w6rr15` at `23dce5110b`
(= origin/main `aade1bf9c6` + the coordinator's backlog-to-issues commit).
The working tree was not modified. All builds went to the scratchpad
(`CARGO_TARGET_DIR=/tmp/claude-0/s/343238912769/scratchpad/a4/target`);
`git status --short` was empty after every run.

## 0. Method and what was actually run

| What | Command / tool | Result |
|---|---|---|
| Component inventory and contract hygiene | `scratchpad/a4/inv.py` (regex parser over every `.mil/.mll/.msl/.stories.json`, all 98 component units) | tables in §2–§4 |
| Dependency graph, levels, fan-in, cycles, product reach | python over the inventory (`edges.json`) | §2 |
| Build compiler | `cargo build --release -p mosaic-compile` (scratch target) | ok, 2m05s |
| MosaicBook gate as CI runs it | `mosaicbook --check --root code/packages/mosaic … --check-degradations …` | **passed: 61 components, 125 stories, 500 compilations, 3 recorded degradations, 3.8 s** |
| MosaicBook gate over apps | same, `--root code/programs/mosaic` | fails: 35 components "missing explicit .stories.json" (incl. 24 stale toolkit copies) |
| Negative controls (copies in scratchpad) | injected defects, re-ran `--check` and the toolkit's `cargo test` | §3.3: 4 of 6 defect classes pass every component gate |
| Go tests | `go test ./...` in mosaicbook-server and mosaic-docs (with `MOSAIC_DOCS_REQUIRE_COMPILER=1`) | both ok |
| Branch protection | `gh api repos/.../branches/main/protection` | required checks: **only `CI gate` and `Human Languages Books gate`** |
| Issue status | `gh api repos/.../issues/<n>` for 25 program issues | §5 |
| Monkey-patch inventory | `python3 code/scripts/monkey_patch_policy.py inventory` filtered to scope | 26 sites (§7.7) |

Sampled deeply: `mosaic-pkg-toolkit` (all 26 components, both test files),
`mosaic-pkg-card-browser`, `mosaic-pkg-rating-controls` (gate template),
`mosaic-std-foundation`/`std-controls`, `mosaicbook-server/check.go`,
`stories.go`, `fixtures.go`, `mosaic-docs/README.md`/`coverage.go`,
`mosaic-package-resolver` binding checks, Linux runtime CI job. Read fully:
`mosaic-component-program-v1.md`, `mosaic-product-program-v1.md`, UI19 §0,
the retired `MOSAIC-BACKLOG.md@aade1bf9c6` (its 2026-10-12 stall diagnosis).
Skimmed: `mosaic-pkg-toolkit.md`, `mosaic-unbound-slot-semantics-v1.md`,
`mosaic-editor-convergence-audit-v1.md`, UI29 §2.1, UI38 P1, UI29-2.
**Not checked**: emitter internals (other auditors' scope), every per-app host
file, the iOS/Windows lanes beyond their entry scripts, generated output
correctness.

---

## 1. Top findings, ranked by severity

1. **The component layer is mostly bypassed: 251 raw `Host*` controls vs 22
   toolkit/std mounts in composites and apps (~92% bypass).** 34 of 61 package
   components reach **no product at all** (incl. toolkit `Button`, `Checkbox`,
   `Modal`, `Field`, `Tabs`, all 11 `mosaic-std-*` components); 20 reach exactly
   one product; only 3 (`DraftEditor`, `EmptyState`, `SegmentedControl`) reach
   three. The program rule "never build from a lower-level primitive that a
   landed component already wraps" (component-program §3.1) is not enforced and
   is violated wholesale. Likely cause: toolkit atoms are hard-coded Bootstrap
   hex (426 hex literals vs 16 token refs), dependency style axes are not scoped
   to the call site (#14481 open), and consumers cannot restyle toolkit parts
   (no app `.msl` styles a toolkit part), so products reach past them to own
   their look. The token-driven `mosaic-std-*` layer (0 hex, 80 token refs) is
   the right substrate but has zero consumers.

2. **The component contract is only partly machine-checked, and the gates miss
   whole defect classes (measured with negative controls).** All of these pass
   `mosaicbook --check` *and* the toolkit's 43 Rust tests: an unknown property on
   a kernel primitive (`HostButton ( lable: … )`), unknown style properties in a
   light stylesheet (`backgrund-colour`, `cursr`), a misspelled call-site
   binding on a package component (`Input ( sise: "lg", placehodler: … )`), and
   garbage appended to a `.dark.msl` (MosaicBook only; the Rust round-trip test
   catches that one). Root causes: moslayout has no per-primitive prop schema
   (`ErrorKind` has no unknown-prop kind, `moslayout-compiler/src/lib.rs:648-670`);
   no package opts into mosstyle v2's closed property table (`[styles] version = 2`
   appears in 0 manifests); the resolver silently filters undeclared call-site
   props (`mosaic-package-resolver/src/lib.rs:1270-1280`, "F2's
   UnknownSlotBinding" not built); MosaicBook compiles only the light theme
   (`stories.go:181-186`); the toolkit's native gate uses `theme: None`
   (dark-wins), so light-only drops are invisible there.

3. **"Passes MosaicBook" proves "compiles", not "works".** `--check` compiles
   each story on html/webcomponent/react/paint and checks a PNG signature
   (`check.go:221-237`). No output comparison, no rendered/visual baseline, no
   a11y check, no interaction/event check, no native backend. 48 of 61
   components have a single *empty* `Default` story (fixtures `{}`), 24 of them
   contain `If`/`For` branches never exercised; only 83 of 587 declared slots
   (14.1%) are ever given a fixture value; 219 declared events have zero
   behavioural tests at component level. The gate is also **not required**:
   branch protection requires only `CI gate`, which does not run MosaicBook,
   and `mosaicbook.yml`'s path filter omits `mosmodel-compiler`,
   `mosstyle-compiler`, `moslayout-compiler` (direct deps of `mosaic-compile`),
   so a compiler change that breaks stories does not even trigger it.

4. **Composition by containment barely exists.** Composition is compile-time
   textual inlining (`mosaic-package-resolver/src/lib.rs:1556-1567`). There are
   exactly 1 `node` and 1 `list<node>` slot in the corpus, **0 package call
   sites pass children**, named child regions are unbuilt (UI29-2 status, UI38
   P1 unchecked), and the only container (`Surface`) cannot compile in
   isolation on the three web backends (#14685, the 3 recorded degradations).
   mosmodel still lacks records/enums/optional/keyed collections (UI38 P1
   unchecked), so contracts are stringly and positional: 734 `text` slots, 31
   `list<list<text>>`, parallel lists indexed by `i` (`Accordion.mll`,
   `RowHeaderGrid.mll`). Without children/regions and records you cannot build
   `Card`, `Container`, `Toolbar`, `Panel` as building blocks — which is why
   the toolkit manifest still says "Card, Container blocked on UI29-2"
   (`mosaic-pkg-toolkit/mosaic-package.toml`).

5. **Contracts declare slots that do nothing ("inert surface").** Verified
   unused (not referenced in `.mll` and not a style state): `Accordion.open-index`
   (every body always renders), `Navbar.active-index`, `Pagination.active-index`,
   `Select.placeholder`, 10 slots on `CardBrowser`, 6 of 6 on `grid::Column`
   (a no-op marker component), 3 each on `NoteEditor`/`NoteTypeEditor`,
   `ReviewCard.type-answer-correct`; plus 7 dead `onShow*` emits on TaskApp and
   5 on EngramApp. Nothing flags a declared-but-unused slot.

6. **Per-component native evidence is static only; real-platform (E6) evidence
   exists only for whole apps.** 17 of 24 packages have a native degradation
   analysis (15 copy-pasted `native_complete_gate.rs`, two identical byte for
   byte); calendar, card, dialog, grid, project-nav, sheet, spice-workbench have
   none (SpiceWorkbench does not compile on SwiftUI, #16926). Real launches,
   UI Automation, Android emulator UI tests and Paint goldens are per *app*
   (TaskApp, Journal, Engram) inside `mosaic-linux-runtime`/`build` (blocking
   when selected). No component has a native render, pixel baseline, or
   per-component demo app (#14013, #14015 open).

7. **Program stalled at Phase 0/1.** Of component-program §5: A1 is 3/6 done
   (#14036, #14031, #14012 closed; #14013, #14014, #14015 open), A2 partial (site
   deploys; #14026 open), A3 (#14017) not started in substance (17/26 toolkit
   components still have one empty story), Track B was re-scoped into Trestle,
   C1 shipped `SegmentedControl` and `EmptyState` only (Chip, StatusPill, Icon,
   Legend, ValidatedField, InlineEditForm, Composer, StatusPanel, Toolbar,
   ProgressRing all absent — verified 0 `.mil` files), C3 organisms none. **No
   component meets the §7 definition of done** (zero are published, zero have a
   demo app, zero have stories in both themes).

8. **Duplicated building blocks and dead copies.** Two parallel "standard
   libraries" (`toolkit` Bootstrap-hex vs `std-*` token-based; `std-controls`
   re-exports `Button/Input/Checkbox/NumberInput` as thin wrappers over toolkit,
   and declares an unused dep on `std-foundation`); `pkg-dialog::Dialog` vs
   `toolkit::Modal`; three editors (convergence on `DraftEditor` pending
   decision #22254); `toolkit-xaml-showcase` (69 files) and `toolkit-multi-demo`
   (12 files) are drifted copies of toolkit sources (32/37 and 11/12 files
   differ) with no BUILD/README/CHANGELOG, plus `hello-dialog-xaml` (no
   BUILD/README/CHANGELOG). Thousands of lines of hand-written per-backend host
   code per app (Venture 8,018 LOC across 7 backends; TaskApp web 5,697; Engram
   3,887) duplicate behaviour per host.

9. **Style layer is CSS-in-practice and duplicated per theme.** 2,690 hex
   literal lines vs 98 token-reference lines across component `.msl`; 4,790 of
   6,398 light-theme lines (75%) are identical in the dark file. TaskApp's
   ratchet still allows hundreds of native style drops
   (`code/scripts/taskapp_native_control_contract.py:22`).

10. **Governance/doc drift.** `mosaic-unbound-slot-semantics-v1.md` says
    PROPOSED while `SlotBindingMissing` is implemented and live
    (`mosaic-package-resolver/src/lib.rs:1198,1594`); `mosaic-pkg-toolkit.md`
    is "Status: draft" at v0.16 and claims every component exposes an ARIA
    label slot (only `Spinner` of 26 does); `mosaic-docs/README.md` says
    "components have no stories yet"; toolkit CHANGELOG has 0.5–0.16 all as
    `[Unreleased]` while 5 manifests pin `"0.16.0"`; markdown backlogs remain
    in `programs/mosaic/task-app/BACKLOG.md` (728 lines) and
    `venture-browser/ACCEPTANCE-BACKLOG.md` (564 lines) (CLAUDE.md rule 9);
    only 3 of 24 packages have their own spec; mosaicbook-server BUILD lacks
    `go vet` (rule 15).

---

## 2. The component dependency graph

### 2.1 Levels

L0 = kernel. The compiler knows 21 `Host*` primitives
(`moslayout-compiler/src/lib.rs:157-190`; a second hand-maintained copy lives
at `mosaic-package-resolver/src/lib.rs:172-200`) plus layout primitives
(`Box Row Column Stack Text Image Spacer Divider Icon Path If/Else For Col`).
Kernel use across all components (excluding stale copies):

| Primitive | uses | | Primitive | uses |
|---|---|---|---|---|
| HostButton | 191 | | HostTooltip | 4 |
| HostInput | 58 | | HostRadio / HostDialog / HostDraggable / HostTableColGroup | 3 each |
| HostNumberInput | 15 | | HostDropTarget, HostNavigationSplit | 2 each |
| HostCheckbox, HostScroll | 8 each | | HostSlider, HostSurface | 1 each |
| HostLink | 7 | | **HostSwitch, HostProgressRing, HostTableFoot** | **0** |
| HostTable/Head/Body | 4 each | | Text 350, Column 158, Row 157, If 138, Box 102, For 73 | |

`HostProgressRing` exists but TaskApp still hand-rolls a CSS donut with 9
`ring-*` parts (TR-2, #13176 open); `HostSwitch` has no wrapper or consumer.

Level = 1 + max(level of children). Graph (package components + apps):

| Level | Nodes |
|---|---|
| L1 (directly on kernel) | all 26 toolkit, 6 foundation, `std-controls::Slider`, calendar, card, checklist, collection-actions, deck-options, deck-stats, dialog, draft-editor, grid::Cell, grid::Column, note-type-editor, project-nav, rating-controls, review-actions, review-history, session-progress, spice-workbench; apps PhotoPicker, VentureChrome, HelloDialog, visicalc FormulaBar/VisiCalcStartup |
| L2 | card-browser (toolkit Input/ListGroup/Select), grid::Grid & RowHeaderGrid (Cell), note-editor (DraftEditor), notes (DraftEditor, RecordList), review-card (RatingControls), std-controls Button/Checkbox/Input/NumberInput (toolkit), JournalApp |
| L3 | sheet (grid::Grid, toolkit Select), EngramApp (12 packages), visicalc Grid & VisiCalc |
| L4 | TaskApp (TaskApp → Sheet → Grid → Cell → Host) |

* **Depth:** 4 (one chain). Inside the library the composition depth is 1:
  **no toolkit component composes another toolkit component** (Field is
  label + raw `HostInput`, not `Input`; Modal uses raw `HostButton`, not
  `Button`; SegmentedControl/Tabs/ButtonGroup/Nav each re-implement
  "For over HostButton with a selected state").
* **Cycles:** none (verified by DFS).
* **Manifest vs use:** every `pkg::` reference is declared (the build tool and
  resolver enforce it); one declared-but-unused dependency:
  `mosaic-std-controls` → `mosaic-std-foundation`.
* **Fan-in (component-level):** DraftEditor 3, EmptyState 3, RecordList 3,
  SegmentedControl 3, grid::Cell 2, grid::Grid 2, toolkit Input 2, Select 2;
  everything else ≤1. **31 package components have fan-in 0** (17 toolkit, all 6
  `std-foundation`, all 5 `std-controls`, Dialog, grid::Column, SpiceWorkbench).

### 2.2 Product reach (transitive, over task-app, journal-app, engram-app, visicalc, venture-browser, photo-picker, hello-dialog)

| Products reached | Count | Components |
|---|---|---|
| 0 | 34 | Dialog, grid::Column, SpiceWorkbench, toolkit {Accordion, Alert, Badge, Breadcrumb, **Button**, ButtonGroup, **Checkbox**, DropdownMenu, **Field**, InputGroup, **Modal**, Nav, Navbar, NumberInput, Pagination, Radio, Spinner, **Tabs**, Toast, Tooltip}, all 5 std-controls, all 6 std-foundation |
| 1 | 20 | Calendar, ChecklistRun, Notes, ProjectNav, Sheet (TaskApp); Card (Journal); CardBrowser, CollectionActions, DeckOptionsPanel, DeckStatsPanel, NoteEditor, NoteTypeEditor, RatingControls, ReviewActions, ReviewCard, ReviewHistoryPanel, SessionProgress, toolkit Input, toolkit ListGroup (Engram); RowHeaderGrid (VisiCalc) |
| 2 | 4 | grid::Cell, grid::Grid (TaskApp, VisiCalc); RecordList (Journal, TaskApp); Select (Engram, TaskApp) |
| 3 | 3 | DraftEditor, EmptyState, SegmentedControl (TaskApp, Journal, Engram) |

VentureChrome (53 slots, 36 emits, 34 raw HostButtons) and SpiceWorkbench
(130 slots, 47 emits, 34 HostButtons, 148 parts, 0 package reuse) are built
entirely on raw kernel primitives.

### 2.3 Raw-primitive use in composites and apps (where a toolkit wrapper exists)

| Unit | HostButton | HostInput | HostNumberInput | HostCheckbox | If | Else | parts | pkg mounts |
|---|---|---|---|---|---|---|---|---|
| task-app::TaskApp | 22 | 11 | 0 | 0 | 47 | 22 | 164 | 10 |
| venture-browser::VentureChrome | 34 | 2 | 0 | 0 | 5 | 0 | 87 | 0 |
| spice-workbench::SpiceWorkbench | 34 | 13 | 0 | 0 | 0 | 0 | 148 | 0 |
| deck-options::DeckOptionsPanel | 0 | 6 | 13 | 3 | 0 | 0 | 78 | 0 |
| card-browser::CardBrowser | 11 | 1 | 1 | 1 | 1 | 0 | 37 | 3 |
| journal-app::JournalApp | 11 | 4 | 0 | 0 | 19 | 6 | 41 | 11 |
| note-type-editor::NoteTypeEditor | 7 | 6 | 0 | 1 | 0 | 0 | 39 | 0 |
| collection-actions | 7 | 0 | 0 | 0 | 0 | 0 | 36 | 0 |
| engram-app::EngramApp | 0 | 0 | 0 | 0 | 16 | 2 | 46 | 24 |

EngramApp is the one real composition success: its root uses only packages
plus `HostScroll`. TaskApp has improved since the program was written
(47→22 raw HostButtons, segmented control replaced) but still has 47 `If`/22
`Else`, 159 styled parts, and hand-rolled chips (5), pills (6), progress ring
(9 parts) and legend (4) — the L1 atoms the program called for are still
missing.

---

## 3. What a component's contract is today, and what is machine-checked

### 3.1 The contract surface

A component is a three-file unit: `X.mil` (interface), `X.mll` (layout),
`X.light.msl`/`X.dark.msl` (style), plus optional `X.stories.json`, inside a
package described by `mosaic-package.toml` (`[components].exports`,
`[dependencies]` with caret versions, optional `[styles].token_palette`).

| Contract element | Where declared | Machine-checked? |
|---|---|---|
| Slot names and types (`text`, `bool`, `number`, `list<T>`, `one-of …`, `node`) and defaults | `.mil` | **Yes** — mosmodel compiles; moslayout rejects `UnknownSlot`/`UnknownEmit`/`UnboundName`/`DuplicatePart` |
| Events and payload types (`emit onX ( index : number )`) | `.mil` | names yes; payload type at call sites not checked by component gates; Engram/Journal have app-level `adapter_event_contract.rs` |
| Required slots bound at each `pkg::` call site | resolver | **Yes** — `SlotBindingMissing` (verified with a negative control, §3.3) |
| Extra / misspelled call-site bindings | resolver | **No** — silently dropped (`resolver/src/lib.rs:1270-1280`) |
| Declared package dependency for every `pkg::` | resolver + build-tool `internal/resolver/mosaic.go` | **Yes** (fail-closed manifest reader) |
| Kernel primitive props (names, types) | none central | **No** — only `For`/`If` are validated (`InvalidPrimitiveUsage`); `HostButton ( lable: … )` passes |
| Style parts exist in layout; states match slot axes | `.msl` vs part map | **Yes** — `compile_with_slot_states` (UI49: one-of values and bool slots become states) |
| Style property names/value types | mosstyle v2 table | **No in practice** — v2 checker exists (`mosstyle-compiler/src/v2.rs`) but 0 manifests set `[styles] version = 2` |
| Theme parity (light/dark same parts/states) | — | Not checked; measured parity is good (67/68 pairs; `visicalc/Grid.dark.msl` lacks `even`/`odd` states; `pkg-dialog` has no light theme) |
| States (variant, size, disabled, selected) | UI49 slot-owned states, UI86 `selected` | partially: 8 `one-of` slots in the whole library; selection state wired in SegmentedControl/Tabs/ListGroup only |
| A11y | `a11y-role`/`a11y-label`/`a11y-hidden` props | not required, not checked; present in 13 of 61 package components; only Spinner has an a11y slot |
| Slot actually used | — | **No** — see finding 5 |
| Native expressibility | `native_complete_gate.rs` (17/24 packages) via `analyze_package_degradations` | yes, statically, 5 native backends; toolkit covers one theme |
| Fixture validity | MosaicBook `validateStoryFixtures` (`fixtures.go:120-151`) | names, types, list element types, one-of membership; **not coverage** |

### 3.2 Stories and fixtures

`--check` over `code/packages/mosaic`: 61 components, 125 stories.

* 48/61 have exactly one story named `Default` with `"fixtures": {}`.
* 13 have meaningful multi-state stories: `Button` (12: 8 variants, 3 sizes,
  disabled), `Alert`/`Badge` (8 variants each, 8/8 one-of coverage),
  `SegmentedControl` (11 incl. long labels, disabled, vertical, no selection),
  `Spinner` (6; 3/8 variants), `Toast` (4; 4/8 variants), `Input` (3 sizes),
  `EmptyState` (4 incl. long text), `RecordList` (4), `ChecklistRun` (3),
  `DraftEditor` (5), `NoteEditor` (4), `Notes` (5 incl. empty and long body).
* 24 empty-story components contain `If`/`For` branches never rendered
  (e.g. ListGroup, Tabs, Select, Calendar, Grid, CardBrowser, SpiceWorkbench).
* Slot fixture coverage: 83/587 slots (14.1%).
* No story is ever rendered in the dark theme by MosaicBook
  (`stories.go:181-186` prefers `.light.msl`).
* App roots have no stories (#22236): `--check --root code/programs/mosaic`
  reports 35 "missing explicit .stories.json".
* Form-factor layouts (`*.touch.mll`, `*.desktop.mll`) are not discovered
  (#22235; EngramApp.touch.mll, visicalc Grid/FormulaBar).

### 3.3 Negative controls (gates tested against injected defects)

Copies of `code/packages/mosaic` in the scratchpad; the compiler built from HEAD.

| # | Injected defect | `mosaicbook --check` | toolkit `package_compiles` (40) | toolkit `native_complete_gate` (3) |
|---|---|---|---|---|
| a | Unknown style props `backgrund-colour`, `cursr` in `Button.light.msl` | **pass** | **pass** | **pass** (gate analyses dark only) |
| b | Unknown primitive prop `HostButton ( lable : slot: label , … )` in `Button.mll` | **pass** | **pass** | **pass** |
| c | Misspelled call-site bindings `sise:`, `placehodler:` on `pkg::mosaic-pkg-toolkit::Input` in `CardBrowser.mll` | **pass** | not run | not run |
| d | Garbage line appended to `Badge.dark.msl` | **pass** | would fail (compiles both themes, `package_compiles.rs:186-198`) | n/a |
| e | Same unknown style prop in `Button.dark.msl` | not run | **pass** | **FAIL** on all 5 native backends (`style.property-dropped`) — correct |
| f | Removed required binding `value:` on `Input` in `CardBrowser.mll` | **FAIL** (`SlotBindingMissing`) — correct | n/a | n/a |

So: a misspelling in a light stylesheet, a misspelled primitive prop, or a
misspelled call-site binding ships green through every component gate.

---

## 4. Evidence that a composed component works on every backend

| Evidence | What it proves | Scope | CI status |
|---|---|---|---|
| `package_compiles.rs` (24 packages; 224 test fns incl. native gates, `cargo test` via BUILD) | `.mil/.mll/.msl` round-trip through the three IR compilers; many `source.contains("pkg::…")` string assertions; toolkit has per-component interface tests | per package | **blocking** (CI gate → `build`) when the package or a dependency changes (build tool maps Mosaic manifest deps, `build-tool/internal/resolver/mosaic.go`) |
| `native_complete_gate.rs` (15 packages + engram/journal apps; std-* inline) | static analysis: zero capability degradations and pinned style drops on xaml/swiftui/qt/flutter/compose, with inverse ratchet | per package, one theme in toolkit | blocking (same) |
| `mosaic-package-resolver` repository guard | every `.mll` in the repo compiles and binds required slots; manifest versions resolve | repo-wide | blocking (repository input consumer, `build-tool/repository_inputs.go:1-40`) |
| `mosaicbook.yml` `--check` | every story **compiles** on html/webcomponent/react/paint; PNG signature; stale recorded degradations fail | packages only | **informational** (not a required check; recent main runs green) |
| `deploy-mosaic-docs.yml` validate | docs generator tests; golden *emitted-source* snapshots of one gallery component on 9 backends (`mosaic-docs/testdata/gallery/*.golden`); 9 panes | gallery only | informational |
| `mosaic-linux-runtime` job (`ci.yml:2946-4477`) | Qt/Flutter/Compose project builds of a toy Counter conformance app and TaskApp; 5-second offscreen launch survives (`timeout` exit 124) and log free of errors; `taskapp_native_control_contract.py` source contract; Android builds and emulator UI tests for Trestle, Journal, Engram | **apps** | blocking when selected (`mosaic_*_runtime_ci_acceptance.py`; prefix `mosaic/mosaic-pkg-` triggers it, `mosaic/mosaic-std-` does not) |
| Windows/macOS legs in `build` | WinUI TaskApp UIA smoke (`taskapp-xaml-smoke.ps1`), Swift runtime | apps | blocking when selected |
| TaskApp Paint goldens | `task-app/tests/golden/TaskApp.{light,dark}.png` | one app | blocking via package tests |
| Per-component native render / pixel baseline / demo app | — | — | **absent** (#14013, #14015) |
| Per-component interaction/event test | — | — | **absent** (no harness drives a component in isolation) |
| Property tests / fuzzing (E3/E4) | — | — | **absent** (0 in scope) |

Verdict: for an individual component, the strongest evidence is "compiles on
4 web/paint backends (light theme) + statically expressible on 5 native
backends (one theme for toolkit)". Visual and behavioural correctness is only
established for three apps as wholes, which is exactly the "proven only inside
a larger app" failure mode the component program §7 forbids.

---

## 5. How far `mosaic-component-program-v1` progressed

| Item | Issue | State | Evidence |
|---|---|---|---|
| A1 variants work | #14036 | closed 2026-09-20 | Button/Alert/Badge/Toast/Spinner/Input states in `.msl`; 8-of-8 story coverage for Button/Alert/Badge |
| A1 stories possible | #14031 | closed | 61 `.stories.json` |
| A1 gate in CI | #14012 | closed | `mosaicbook.yml` — but not required, browser-only, compile-only |
| A1 native previews | #14013 | **open** | drop panel only (UI19 §13) |
| A1 publishing | #14014 | **open, decision-needed** | `mosaic-package-publishing-v1.md` PROPOSED 2026-10-26 |
| A1 per-component demo app | #14015 | **open, not started** | no generator exists |
| A2 docs site | #14026 | open (partial) | `deploy-mosaic-docs.yml` publishes `mosaic/`; html previews only; no downloads |
| A3 toolkit to §7 contract | #14017 | **open** | 17/26 toolkit components still one empty story |
| B Checklist | #14027/#14018 | re-scoped/closed | became `mosaic-pkg-checklist::ChecklistRun` (one monolith, not ChecklistItem/DecisionNode/Runner/TemplateEditor) inside Trestle |
| C1 atoms/molecules | #14016 closed; #22252 open | SegmentedControl, EmptyState shipped; Chip, StatusPill, Icon, Legend, ValidatedField, InlineEditForm, Composer, StatusPanel, Toolbar, ProgressRing: 0 `.mil` files |
| C2 kernel gaps | #14003 open | `HostNavigationSplit` shipped and used by TaskApp/Journal; UI48 environment on 5 native backends, web pending |
| C3 TaskApp organisms | — | none (TaskRow/TaskList/Board/Gantt: 0) |
| §7 DoD | — | **0 components fully done** |

Where and why it stalled (combining the evidence above with the retired
backlog's 2026-10-12 diagnosis, `MOSAIC-BACKLOG.md@aade1bf9c6` lines 36-101):

1. *Driver mismatch.* The method is leaf-first but the work kept arriving
   product-first (Engram parity, VisiCalc, Venture, Trestle releases). Products
   built their own composites directly on `Host*`; 20 components exist with one
   consumer. The product program (#14415) diagnosed this and still did not add
   an enforcement mechanism.
2. *No loop for the component track.* Agent loops drove TaskApp and other
   areas; MosaicBook had no commits between #15442 (2026-09-17) and the
   2026-10 triage; the queue was not small-itemised.
3. *Decisions unmade.* Publishing (#14014), unbound-slot semantics (#22251,
   although the core rule is now implemented), editor convergence (#22254),
   rich card content (#22258), SwiftUI Path (#13206).
4. *Language gaps block building blocks*: no children/named regions, no
   records, unscoped dependency style axes (#14481), mosstyle v1 open set.
   Containers and restylable atoms are impossible or awkward, so consumers
   bypass the toolkit.
5. *Gates that report green on empty fixtures.* The `--check` gate made
   "every component has a stories file" true without making stories
   meaningful; nothing requires coverage.

---

## 6. Apps: how they compose packages

| App | Root slots/emits | Package deps | Raw-control count | App-level evidence |
|---|---|---|---|---|
| task-app (Trestle) | 83 / 64 | toolkit, sheet, calendar, notes, project-nav, checklist | 22 HostButton, 11 HostInput, 47 If | 14 Rust tests, Paint goldens, Qt/Compose/Flutter launch, Android UI test, WinUI UIA smoke; `BACKLOG.md` 728 lines |
| engram-app | 262 / 89 (god-interface), `.touch.mll` variant | 11 packages | 0 | 44 Rust tests incl. adapter event contract, snapshot quarantine; Android UI test; 3,887 LOC hand-written hosts |
| journal-app | 32 / 22 | toolkit, draft-editor, card | 11 HostButton | 14 Rust tests, adapter contract, web host vitest, Android UI test |
| visicalc | 4 components, local `Grid` wrapper over `pkg-grid` | grid | few | 5 Rust tests; `visicalc.yml` web |
| venture-browser | 53 / 36 | none | 34 HostButton | 33 tests; 8,018 LOC hosts; `ACCEPTANCE-BACKLOG.md` 564 lines |
| photo-picker-app | 2 / 1 | none | 1 | 3 tests |
| hello-dialog-xaml, toolkit-multi-demo, toolkit-xaml-showcase | — | — | — | no BUILD/README/CHANGELOG; stale toolkit copies |

App roots are where screens, navigation and state wiring live; there is no L3
"screen" layer between packages and the app root (e.g. Engram's Study, Browse,
Add, Options, Stats screens are If-branches inside `EngramApp.mll`, 455+480
lines), so screens are not independently storied or tested.

---

## 7. Checklist items 1-9 applied to this scope

### 7.1 Contract / spec
Only `mosaic-pkg-toolkit`, `mosaic-pkg-checklist`, `mosaic-pkg-draft-editor`
have their own spec; the others are described in product specs
(`engram-anki-parity-plan.md`, `task-app-*-v1.md`). The toolkit spec is
"draft" and drifted (a11y claim; catalog). Kernel primitive contracts are
spread over ~20 specs (UI29, UI29-1..6, UI31, UI35, UI40, UI58, UI61, UI86 …)
with no single machine-readable table of props/types/events/a11y per primitive.
Public surfaces are small for toolkit atoms (1-6 slots) and large for
product composites (CardBrowser 45 slots, DeckOptionsPanel 50, SpiceWorkbench
130, EngramApp 262).

### 7.2 Size and cohesion
Largest sources: `TaskApp.light.msl` 1,226 / `.dark.msl` 1,218,
`TaskApp.mll` 805, `DeckOptionsPanel.{light,dark}.msl` 505 each,
`EngramApp.touch.mll` 480 / `.mll` 455, `SpiceWorkbench.mll` 439,
`TaskApp.mil` 400, `EngramApp.mil` 369, `JournalApp.mll` 350. God components:
SpiceWorkbench (130 slots/47 emits/148 parts, 28 unstyled parts), EngramApp,
TaskApp, DeckOptionsPanel, VentureChrome. Total component source 22,819 lines
(excluding stale copies) across 138 `.msl` files.

### 7.3 Layering
No upward edges, no cycles. Sideways duplication: toolkit vs std-controls,
Dialog vs Modal, SegmentedControl/Tabs/ButtonGroup/Nav pattern re-implemented
4×, three editors, visicalc local Grid. The kernel primitive name list is
duplicated in moslayout-compiler and mosaic-package-resolver.

### 7.4 Evidence ladder (VER00 §3)
E1: compile/round-trip and source-text assertions only (224 Rust test fns
across the 24 packages, 43 of them in toolkit). E2: app-level only. E3 property: **0**. E4 fuzz:
**0** (also none in mosaicbook-server, which parses JSON and serves HTTP).
Golden: mosaic-docs gallery emitted-source goldens (9), TaskApp Paint PNGs (2).
Conformance corpus shared across backends: `mosaic-app-conformance` Counter
(runtime ABI, not components). Microbenchmarks: none in scope. `.warrant`
files: 0. Coverage thresholds: not defined for declarative components (no
story/slot/branch coverage metric). E6: apps only.

### 7.5 Capabilities (adapted)
Component sources are declarative and touch no host services; the honest
capability surface of a component is its *effects* and *events*. Effects are
declared ad hoc in app manifests (`engram-app/mosaic-package.toml
[host_effects]` kinds `importAnki`/`exportAnki`), not in
`required_capabilities.json` (0 of 33 Mosaic package/app dirs; 0 for
mosaicbook-server/mosaic-docs, which read files, exec the compiler and serve
HTTP). App hosts (application boundary) reach filesystem/storage/network
directly in 17 files (e.g. `engram-app/host/xaml/MosaicHost.cs`,
`venture-browser/host/swiftui/MosaicHost.swift`,
`journal-app/host/web/src/persistence.ts`), re-implemented per backend with no
shared capability contract or attenuation. Generated web components receive
their host through the global `window.mosaicHost` (a global service locator,
rule 16), assigned in production code (`task-app/host/web/src/webcomponent.ts:243`,
`engram-app/host/web/engram-host.mjs:50`).

### 7.6 Robustness (adapted)
Inputs here are fixtures/slot data at runtime and repo files at build time.
`For` over unbounded lists has no virtualization contract (only some native
table widgets virtualize implicitly, UI31 §327-332); VisiCalc measured
242-469 ms native selection latency (VC-2, #16865). Parallel lists indexed by
`i` have no length agreement check (`Accordion.mll` `bodies[i]`). MosaicBook:
binds 127.0.0.1 with DNS-rebinding defence (`security.go`), caps compiler
output and degradation reports, but reads `.stories.json` and the degradations
file with unbounded `os.ReadFile` (`stories.go:491`, `check.go:50`) — low risk,
local files. No `unsafe` in scope.

### 7.7 Monkey patching / global state
26 inventoried sites in scope (`monkey_patch_policy.py inventory`):
task-app web tests (boot 4, theme 5, webcomponent-host 2, startup-recovery
`vi.mock` 1), `webcomponent.ts` 1, engram `engram-host.mjs` 1, venture
interaction tests 4, `visicalc/release-tests/workbook.spec.mjs` 2 (overrides
`window.showSaveFilePicker`), Python script tests 5 (`mock.patch.object`).

### 7.8 Error model
Compiler errors are typed with positions/paths (resolver errors name the
mount path, e.g. `Column[card-browser] > Row[…] > pkg::…::Input#2`).
Silent drops are the problem: unknown primitive props, unknown style
properties (web backends), misspelled call-site bindings, inert slots, and
light-theme-only style drops pass. Native drops are recorded as degradations
and ratcheted.

### 7.9 Docs hygiene
All 24 packages and 6 real apps have README + CHANGELOG(.d) + BUILD;
`hello-dialog-xaml`, `toolkit-multi-demo`, `toolkit-xaml-showcase` have none.
Doc drift listed in finding 10. Literate comments in `.mil/.mll/.msl` are
generally good (toolkit and gates especially).

---

## 8. Scorecard

Tests = `#[test]` fns in `tests/*.rs`. Native gate = static degradation
analysis. Stories = count (E = one empty Default). Caps = `required_capabilities.json`.

| Package | Tests | Native gate | Stories | Prop/Fuzz | Caps | Biggest file (LOC) | Notable risk |
|---|---|---|---|---|---|---|---|
| mosaic-pkg-toolkit (26) | 43 | yes (dark only) | 9 storied, 17 E | 0/0 | no | SegmentedControl.mll 116 | 0 products for 17 comps; hex-hardcoded; inert slots |
| mosaic-std-foundation (6) | 3 | inline | 6 E | 0/0 | no | 9 | no consumers; Surface fails web isolation |
| mosaic-std-controls (5) | 4 | inline | 5 E | 0/0 | no | 22 | duplicates toolkit; unused dep |
| mosaic-pkg-grid (4) | 16 | **no** | 4 E | 0/0 | no | Grid.mll 176 | Column no-op; 9 unstyled parts |
| mosaic-pkg-sheet | 6 | **no** | E | 0/0 | no | 97 | single consumer |
| mosaic-pkg-calendar | 6 | **no** | E | 0/0 | no | 230 | single consumer |
| mosaic-pkg-card | 5 | **no** | E | 0/0 | no | 49 | misfits M1-M6 in Journal |
| mosaic-pkg-dialog | 6 | **no** | E | 0/0 | no | 74 | no light theme; dup of Modal; 0 consumers |
| mosaic-pkg-project-nav | 5 | **no** | E | 0/0 | no | 112 | single consumer |
| mosaic-pkg-spice-workbench | 3 | **no** | E | 0/0 | no | 439 | god component; no SwiftUI (#16926); no host app |
| mosaic-pkg-draft-editor | 8 | yes | 5 | 0/0 | no | 84 | — (best example) |
| mosaic-pkg-notes | 16 | yes | 5 | 0/0 | no | 129 | editor convergence pending |
| mosaic-pkg-note-editor | 15 | yes | 4 | 0/0 | no | 201 | 3 inert slots |
| mosaic-pkg-checklist | 7 | yes | 3 | 0/0 | no | 104 | monolith |
| mosaic-pkg-card-browser | 8 | yes | E | 0/0 | no | 266 | 10 inert slots; raw HostButtons beside toolkit |
| mosaic-pkg-deck-options | 8 | yes | E | 0/0 | no | 505 | 50 slots, 78 parts, 0 reuse |
| mosaic-pkg-note-type-editor | 8 | yes | E | 0/0 | no | 264 | 3 inert slots |
| 6 other Engram pkgs (collection-actions, deck-stats, rating-controls, review-actions, review-card, review-history, session-progress) | 8-9 each | yes | E | 0/0 | no | ≤243 | single consumer, Engram-shaped |
| engram-app | 44 | yes | none | 0/0 | no | 480 | 262-slot root; 3,887 LOC hosts |
| task-app | 14 | via CI lanes | none | 0/0 | no | 1,226 | 159 parts; markdown backlog |
| journal-app | 14 | yes | none | 0/0 | no | 350 | — |
| venture-browser | 33 | — | none | 0/0 | no | 304 | 8,018 LOC hosts; markdown backlog |
| visicalc | 5 | — | none | 0/0 | no | 143 | dead style parts (9) |
| mosaicbook-server | 82 Go | n/a | n/a | 0/0 | no | stories.go 560 | compile-only gate; light only; no `go vet` in BUILD |
| mosaic-docs | 5 Go | n/a | n/a | 0/0 | no | main.go 447 | stale README |

---

## 9. Proposed decomposition into verified building blocks

The principle: a block is the smallest unit with a **typed contract that a
machine checks** and **evidence produced in isolation**, and a block at level
N may compose only blocks at level < N that are already verified. Promotion
is gated, not conventional.

### 9.1 The block contract (one manifest per component, generated where possible)

Add a per-component contract record (e.g. `X.contract.json`, generated from
`.mil` + `--describe`, hand-extended) carrying:

1. **Interface**: slots with types, defaults, `required`; events with payload
   types; child regions (default + named) — compiled from `.mil`.
2. **States**: closed axes (one-of, bool, `selected`, `disabled`, `focus`,
   `error`, `loading`, `empty`, `overflow`) — each must map to a style state
   or a layout branch.
3. **A11y**: role, accessible-name source (which slot), required labels,
   keyboard model (activate / roving focus / dismiss), focus order.
4. **Effects/capabilities**: the effects or host services it may request
   (none for L0-L2), so apps aggregate a real `required_capabilities.json`.
5. **Composition**: which blocks it composes, at which level.
6. **Coverage obligations**: every one-of value, both bool values, lists
   empty/one/many/very-long, text short/long/RTL, every `If` branch, both
   themes, each form factor.
7. **Per-backend status**: expected degradations with issue numbers (today's
   two degradation files unify into this).

Checks that make the contract real (each a small, separately testable gate):

| Gate | Fails when | Fixes finding |
|---|---|---|
| Primitive prop schema (one machine-readable kernel table; moslayout validates props against it) | unknown/mistyped prop on a `Host*` or layout primitive | 2 |
| mosstyle v2 opt-in, package by package (`[styles] version = 2`), leaf first | unknown style property/value | 2, 9 |
| `UnknownSlotBinding` in the resolver | call-site prop names no slot/emit | 2 |
| Inert-surface lint | declared slot/emit not used by layout, style state, or forwarded | 5 |
| Story coverage lint in `--check` | coverage obligation (6) unmet; empty `Default` alone fails for any component with slots | 3 |
| Both themes in `--check` and in every native gate (`THEMES = [None, Some("light")]` in toolkit) | theme-only defects | 2 |
| Bypass lint | a composite at L≥2 uses a raw `Host*` that a verified L1 block wraps (allowlist with reasons, shrink-only ratchet) | 1 |
| Behaviour harness: drive a component's compiled model headlessly (fixture in → event out), one `scenario` per event | event not emitted / wrong payload | 3 |
| Visual baseline per story on Paint (light+dark), then native snapshots per backend as #14013 lands | pixel regression | 3, 6 |
| Shared gate crate/tool replacing 24 `package_compiles.rs` + 15 `native_complete_gate.rs` copies (`mosaic-compile check-package`) | — | 6 |

Make `mosaicbook --check` (expanded as above) part of `CI gate` (or a required
check) and fix its path filter to include `mosmodel-compiler`,
`mosstyle-compiler`, `moslayout-compiler` and `code/programs/mosaic/**`.

### 9.2 The blocks, leaf first

**L0 — kernel primitives (verify first; contract = the kernel table).**
For each of the 21 `Host*` plus layout primitives: one machine-readable entry
(props, types, events, a11y role, per-backend lowering status), one
conformance fixture per prop rendered on Paint + every backend that can run,
and a degradation entry where a backend cannot. Order by use: HostButton (191
uses), HostInput (58), HostNumberInput, HostCheckbox, HostScroll, HostLink,
HostTable family, HostDialog, HostTooltip, HostRadio, HostDraggable/DropTarget,
HostNavigationSplit, HostSlider, HostSurface, HostSwitch, HostProgressRing.
Prerequisite language work that is part of L0: default + **named child
regions** (UI29-2), **records/enums/optional** in mosmodel (UI38 P1),
call-site-scoped dependency style axes (#14481).

**L0.5 — design tokens and typography (std-foundation).** Make the token
palette the only colour/spacing source for blocks: `DisplayText`,
`HeadingText`, `BodyText`, `CaptionText`, `FoundationIcon`, `Surface`.
Verify Surface with a composition fixture (#14685) — it is the first
container and proves children work.

**L1 — atoms (one block = one native control + tokens + states + a11y).**
Converge `toolkit` and `std-controls` into one token-driven set (keep toolkit
names, std semantics): Button, IconButton, Input, TextArea (HostInput
multiline), NumberInput, Checkbox, Radio, Switch (HostSwitch), Slider, Link,
Badge, Spinner, ProgressRing (HostProgressRing), Chip, StatusPill, Icon,
Tooltip. Each: full coverage stories, both themes, behaviour scenarios, a11y
label slot, zero raw-hex.

**L2 — molecules (compose only L1 + layout).** Field / ValidatedField
(rebuilt on Input + Text + Alert, not raw HostInput), SelectableGroup (one
shared "For + selected" block underlying SegmentedControl, ButtonGroup, Tabs
header, Nav, ListGroup — replacing four re-implementations), Select,
DropdownMenu, Alert, Toast, EmptyState, Legend, Breadcrumb, Pagination,
SearchBox (Input + Button), Toolbar.

**L3 — containers and organisms (need child regions).** Card (header/body/
footer regions), Panel/Section, Modal/Dialog (one block), Accordion (with
real `open-index`), Tabs (header + panel region), RecordList/List,
SplitView (HostNavigationSplit), Grid/Table, DraftEditor (the converged
editor), Calendar, ChecklistRun decomposed into ChecklistItem + DecisionNode.

**L4 — screens (new, explicit layer).** One component per screen with its own
stories and behaviour scenarios: Engram Study/Browse/Add/Options/Stats,
Trestle List/Board/Calendar/Notes/Checklists, Journal Timeline/Entry. Today
these are `If` branches inside app roots.

**L5 — apps.** App root = navigation + screen mounts + effect wiring only,
with a generated `required_capabilities.json` aggregated from block effects,
and the existing app E6 lanes as the final rung.

### 9.3 Verification order (one small PR each, leaf to root)

1. Gate fixes with negative controls first (so later work cannot pass
   vacuously): both-theme MosaicBook + toolkit native gate; `UnknownSlotBinding`;
   kernel prop table + validation; inert-surface lint (report-only, then
   ratchet); `--check` coverage lint (report-only, then ratchet); make the
   MosaicBook gate required and fix its path filter.
2. Shared `check-package` tool replacing the copy-pasted test files.
3. L0 kernel table + per-primitive conformance fixtures; child regions;
   records (language work is the long pole — spec first).
4. L0.5 tokens; Surface in isolation (#14685).
5. L1 atoms, in demand order: Button, Input, Checkbox, SegmentedControl's
   SelectableGroup base, EmptyState, ProgressRing, Chip, StatusPill, Icon.
   Turn on mosstyle v2 per package as each atom lands.
6. L2 molecules, then migrate the three highest-fan-in consumers
   (TaskApp, CardBrowser, DeckOptionsPanel) off raw Host controls via the
   bypass ratchet.
7. L3 containers once child regions exist (Card, Modal/Dialog merge, Tabs,
   Accordion), then the converged DraftEditor.
8. L4 screens extracted from EngramApp / TaskApp / JournalApp with stories.
9. Per-component demo apps and native snapshots (#14015, #14013) generated
   from the contract + stories; publishing (#14014) after the decision.

Delete or regenerate the stale copies (`toolkit-xaml-showcase`,
`toolkit-multi-demo`, `hello-dialog-xaml`) as part of step 9, and move
`task-app/BACKLOG.md` and `venture-browser/ACCEPTANCE-BACKLOG.md` to issues.
