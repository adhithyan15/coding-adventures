# UI97 — The first Mosaic cutover: one small screen, and the bricks under it

**Status:** Draft for owner review, 2026-12-28. Nothing here is implemented.
The recommendation in §3.5 and the questions in §8 are open.
**Number:** UI97, the next free number after
[UI96](UI96-fake-platforms-and-host-ports.md).
**Builds on:**
[UI92](UI92-mosaic-verified-building-blocks.md) (the block ladder),
[UI93](UI93-engram-retire-electron.md) (Engram leaves Electron),
[UI94](UI94-readable-mosaic.md) (no typo can pass),
[UI95](UI95-mosaic-component-warrants.md) (one Warrant file per component),
[UI96](UI96-fake-platforms-and-host-ports.md) (fake hosts, the `Kit`, the
semantic tree, agents),
[UI19](UI19-mosaicbook.md) (MosaicBook),
[BR04](BR04-repo-owned-dom.md) (`DomPort`),
[PF02](PF02-every-page-responsive-acceptance.md) (every page responsive),
[VER00](VER00-verified-shipping-program.md) (the evidence ladder and the ship
gate).
**Evidence:** read from `origin/main` at `0e2a2ffcb5b` on 2026-12-28, plus two
local branches that are not on main (§5.1). Nothing was built or run for this
draft. Where a claim was not checked, the text says so.

---

## 1. Why this exists

The owner asked what stops Mosaic from replacing every Electron app in the
repository, and then said how to get there:

> "What is preventing it from getting used to replace all our electron based
> apps and build amazing native apps everywhere?"

> "I do not need a big app to be done until cutover. What I need is small
> things to be done until cutover so that we can build the big bricks necessary
> to build more complex apps and while on the way, we can also figure out that
> we are missing Mosaic language features and others that prevent more complex
> apps from being built. Or we need certain package to be built for safe data
> ingest and others."

> "This is why I had suggested to you that we should be producing components or
> component showcases for each small component that we build. MosaicBook was an
> attempt at pushing you towards that. And then we need to be able to make more
> and more complex apps with these small components each of which is
> extensively tested."

So this spec does four things:

1. says why cutover stalls today, with evidence (§2);
2. picks one small, real, shipped screen as the first thing to cut over (§3);
3. says exactly when that cutover is done (§4);
4. lists the bricks under it, in order, each with its Warrant file, its
   MosaicBook showcase entry and its tests (§5), and records what the work
   shows to be missing (§6).

A **cutover** here means: a piece that ships today on Electron or on a
hand-written web stack is built from Mosaic components instead, on the
verified path of UI92 to UI96, and the old path for that piece is removed.

A **brick** is one small pull request with an exit test that fails before it
and passes after.

---

## 2. Why cutover stalls today

Ranked by how much each one blocks. Every row has its evidence.

| # | Blocker | Evidence |
|---|---|---|
| 1 | **Nothing has ever crossed on the verified path.** Mosaic already runs products on native hosts, but through the old pipeline: generated views call each toolkit directly, and each host is written by hand. No fake can test that code. | UI96 §3.1: generated views, "Total. Every view is written against the toolkit." UI92 finding 11: 2,200 to 3,700 lines of host template per platform, written six times. |
| 2 | **The `Kit` has one operation.** The contract that generated code is meant to target knows `button` and nothing else. A screen needs text, layout, a text field, a list and a status line at least. | `mosaic-kit/README.md` on branch `claude/ui96-kit-replay-1798435225`: "`Kit`: one method per kernel primitive: `button`". The crate is not on main. |
| 3 | **Apps are not built from components.** Products use raw `Host*` primitives 251 times against 22 component mounts. 34 of 61 package components reach no product. So "small tested components, then bigger apps" is not how the existing apps were made. | UI92 finding 12. |
| 4 | **Components have no contract and almost no showcase.** No package component carries a Warrant file. 48 of 61 components have only an empty story. MosaicBook's check compiles the light theme only and is not a required check. | `code/packages/mosaic/mosaic-pkg-toolkit/src/` has no `.warrant` file. The three pilot contracts live under `code/specs/contracts/mosaic-pilot-*` (UI95 Appendix B). UI92 §3.3 (stories), finding 7 and #22279 (MosaicBook). The contract gate W1 is open as PR #23955. |
| 5 | **The language still lets mistakes through, and lacks types real screens need.** Unknown props and misspelt bindings are accepted (#22278). Expressions are pasted as text into generated code (#22273; #22332 to #22343 are open). There is no record slot type, so every multi-field list is `list<list<text>>` read by index. | UI92 findings 3, 6 and 21. `code/packages/mosaic/mosaic-pkg-toolkit/src/RecordList.mil`: "Mosaic has no record slot type yet". No `mosaic-diagnostics` or `mosaic-expr` crate exists under `code/packages/rust/`, so UI94 bricks B1 to B13 have not landed. |
| 6 | **Accessibility is uneven and no backend has an agent interface.** | #23682 (no agent interface), #23662 to #23679 (unnamed inputs, icons and tables), #23663 (HTML and Web Component output drops `a11y-role`). The agent surface exists only on branch `claude/ui96-agent-replay-1798435225`, and takes no text (§6.1). |
| 7 | **Host services that real apps need are missing or not injected.** | #23687 (no host implements clipboard), #23684 (back never reaches the app), #23685 (no pause, resume or close), #23688 (storage and the UI thread are not injected), #23178 (text input and IME on painted surfaces). |
| 8 | **Our own renderer does not exist yet, so "native" today means shipping someone else's runtime.** Compose ships a JVM, Flutter ships its engine, Qt ships Qt. | UI96 §3.1: "Our own engine: Nothing exists yet." UI93 §3, last column. |
| 9 | **Replacing a released Electron app needs more than UI.** Users' data must move, the window must behave, and native builds are not pinned by hash. | UI93 §5.3 (four gaps), §6 row 8 (the state file is never read by native hosts), §4 ("No Gradle verification metadata, `pubspec.lock` or NuGet lock file"). All nine UI93 slices are still to do. |
| 10 | **The web path is React and Vite, and the tooling still points at Electron.** The scaffold generator offers an `electron-wrapper` template. Ten `mosaic-*` crates and six app cores depend on Serde. | `code/programs/typescript/web-app-scaffold-generator/src/` (`AppTemplate = "visualization" \| "electron-wrapper"`). `Cargo.toml` of `mosaic-app-runtime`, `mosaic-app-wasm`, `mosaic-app-capi`, `mosaic-compile` and others; #14414 is the Serde epic. |
| 11 | **Gates that would hold the line are not merged.** | PR #23708 (capability analyzer on the Mosaic crates) and PR #23955 (W1) are open. #22276: a missing toolchain counts as a pass. |
| 12 | **Nothing Mosaic can be published.** All 19 `mosaic-pkg-*` packages are `publish = false`, and every Mosaic crate has an open publish-gate issue. | #14014; tracker #23655 with one issue per crate. |

Read together: the stall is not one missing feature. Blockers 1 to 4 mean
there is no small proven thing to build on, which is the owner's point. The
first cutover should therefore be chosen to force bricks 1 to 6 into
existence at the smallest possible size, and to stay clear of 7 and 9, which
belong to bigger apps.

### 2.1 The Electron apps in the repository

Counted from each `package.json` and `package-lock.json` on `origin/main`.

| Path | What it is | Hand-written source | npm lock entries | Platform APIs used | Ships? |
|---|---|---:|---:|---|---|
| `code/programs/mosaic/engram-app` (`host/electron/`) | Engram's released desktop host; UI is Mosaic emitted as React | about 400 lines of `host.js` (UI93 §2.2) | 562 (UI93 §4) | window, IPC bridge, file dialogs, state file in `~/.engram`, a sidecar binary | yes, `release-engram.yml` |
| `code/programs/typescript/engram-electron` | old wrapper round a hand-written React app | 152 lines (`electron/main.ts`) | 307 | one window, static files | no; UI93 D5 deletes it |
| `code/programs/typescript/journal-app` | hand-written React journal with an Electron shell | about 2,650 lines; shell is 68 lines | 407 | one window | Electron build retired in `release-journal.yml`; the Mosaic Journal is deployed (`deploy-journal.yml`) |
| `code/programs/typescript/todo-app` | hand-written React to-do app with an Electron shell | about 10,300 lines; shell is 72 lines | 413 | one window | no release workflow; frozen (UI93 D9) |
| `code/programs/typescript/visicalc-electron` | wrapper that loads the Mosaic VisiCalc React bundle | 126 lines (`main.js`) | 13 | one sandboxed window, navigation blocked | no release workflow; frozen (UI93 D9) |
| `code/programs/mosaic/venture-browser` | uses Mosaic's Electron backend | n/a | n/a | n/a | kept until it has another host (UI93 D2) |

Two things follow. Every Electron app that is released is a whole app
(Engram), and UI93 already plans it. Every Electron thing that is small is an
unreleased wrapper, so removing it is a deletion and proves nothing. A small,
real first target has to come from the web side.

---

## 3. Candidate first targets

Each candidate ships from this repository today.

### 3.1 Candidate A: the Code 39 Visualizer (web)

`code/programs/typescript/code39-visualizer`, deployed to GitHub Pages by
`.github/workflows/deploy-code39.yml`. One screen. `src/App.tsx` is 362 lines
of React; `src/styles/app.lattice` is 442 lines, compiled to CSS in the
browser at start-up. The lock file has 238 entries. Its README says the
planned desktop build was an Electron wrapper: "An Electron desktop build can
wrap it later".

The screen: a heading and a short description; one text field ("Value to
encode"); a status line that is an alert when the value is invalid; the
barcode drawn from a `PaintScene`; a list of statistics; and a table of the
encoded characters. A two-button toggle picks between an SVG and a Canvas
Paint VM.

| | |
|---|---|
| **Components** | heading and body text, a panel, a labelled text field with helper text, a status line, a picture with a text alternative, a list of label and value rows |
| **Language features** | a slot type for a drawing supplied by the app; list rows with several fields |
| **Host ports** | none. The app declares no capabilities (`required_capabilities.json` is `[]`), stores nothing, opens no file and uses no clock |
| **Data ingest** | one line of text typed by a person or set by an agent, then validated against 43 allowed characters |
| **Already exists** | the logic in Rust with no dependencies: `code/packages/rust/code39` (316 lines) and `barcode-layout-1d`, producing a `paint-instructions` scene; toolkit `Input`, `Field`, `Alert` and `RecordList`; std-foundation text components; roles `TextField`, `Status`, `Alert`, `Image`, `List` and action `SetValue` in `mosaic-semantics` |
| **Risk** | medium. The picture leaf is new. The web leg of the `Kit` over `DomPort` is unbuilt (BR04 B3, B4, B6) |
| **Teaches** | the first screen on the `Kit`; text input and its hostile cases; live regions; an agent that types; a drawing on every host through the Paint VM; a web build with no React, no Vite and no npm dependency |

### 3.2 Candidate B: the VisiCalc Electron wrapper

`code/programs/typescript/visicalc-electron`: 126 lines that open the Mosaic
VisiCalc React bundle in an Electron window.

| | |
|---|---|
| **Components** | none new; the UI is already Mosaic (`code/programs/mosaic/visicalc`) |
| **Language features** | none |
| **Host ports** | a window |
| **Data ingest** | none in the wrapper |
| **Already exists** | everything; cutting over is deleting the wrapper and adding it to the UI93 ratchet |
| **Risk** | low to delete. High to do properly: a native VisiCalc on the verified path needs `Grid`, the hardest component in the corpus (UI95 C9), and its native bundles are still tracked in #14267 |
| **Teaches** | almost nothing. No brick is forced into existence. The wrapper is not released, so no user would notice |

### 3.3 Candidate C: Journal's timeline screen

The read-only list of entries in `code/programs/typescript/journal-app`
(`src/components/Timeline.tsx`, 106 lines), whose Electron shell UI93 D9
retires. The Mosaic Journal already exists
(`code/programs/mosaic/journal-app`, `code/packages/rust/journal-mosaic-app`)
and is deployed to the web.

| | |
|---|---|
| **Components** | `RecordList`, heading text, an empty state, navigation into an entry |
| **Language features** | record rows; screens as components (UI92 level C4) |
| **Host ports** | storage (state), a clock for dates, lifecycle |
| **Data ingest** | a stored journal file read back from disk |
| **Already exists** | the Mosaic app on the old pipeline; `RecordList` |
| **Risk** | high. Storage is not injected (#23688), apps read the clock directly (#22283), and the screen is only useful with the editor beside it, which needs multi-line text and IME |
| **Teaches** | persistence and state adoption, which are real blockers (row 9 of §2) but belong to the second or third cutover |

### 3.4 Comparison

| | A: Code 39 | B: VisiCalc wrapper | C: Journal timeline |
|---|---|---|---|
| Ships today | yes, Pages | no | yes, web; Electron build retired |
| Size | one screen | one file | one screen of a three-screen app |
| New kernel primitive groups forced | 6 | 0 | 3 |
| Host ports needed | 0 | 1 | 3 |
| Hostile input | typed text | none | a stored file |
| Old dependencies removed | 238 npm lock entries | 13 | none until the whole app moves |
| Can finish without waiting on UI93 | yes | yes | no |

### 3.5 Recommendation: Candidate A, the Code 39 Visualizer

Reasons, in order of weight:

1. **It is the smallest thing that forces the missing bricks to exist.** It
   needs exactly the next primitives after the pilot button: text, layout, a
   text field, a status line, a list and a picture. Nothing in it is optional
   decoration for a first screen.
2. **It needs no host port.** No storage, no files, no clock, no network. So
   the question it answers is clean: can a screen be built from verified
   components and run on fake hosts and real ones? Blockers 7 and 9 stay out.
3. **Its logic is already dependency-free Rust**, and its output is already a
   `PaintScene`. The same scene can be drawn by our own engine and by a
   browser. That exercises the Paint VM on a real product, which is what UI96
   §9 asked for.
4. **It has one small, sharp ingest problem**: a line of text from a person or
   an agent. That is the right size for the first safe-ingest package.
5. **The old path can be removed completely.** React, Vite, the in-browser
   Lattice compiler and 238 lock entries go, and the planned Electron wrapper
   never gets written.

What it does **not** prove: persistence, navigation, multi-line editing, file
dialogs, or a released Electron app moving its users. Those are §7.

Candidate B is not thrown away. Deleting the two unreleased wrappers is cheap
and is offered as question Q5.

---

## 4. Definition of done

The cutover is done when every row below is true. Each is a check that can
fail.

### 4.1 The old path is removed

| # | Check |
|---|---|
| D1 | `code/programs/typescript/code39-visualizer` is deleted. Its history stays in git. |
| D2 | `deploy-code39.yml` builds the page from `code/programs/mosaic/code39-visualizer` and no longer lists any TypeScript package in its path filter. |
| D3 | The deployed page loads no React, no Vite runtime and no Lattice compiler. Its build installs **zero** npm packages (238 lock entries today). |
| D4 | `web-app-scaffold-generator` no longer offers the `electron-wrapper` template, and the Electron exit ratchet (UI93 slice 1) is live with today's set. |
| D5 | The product record and any link to the old page point at the new one. |

### 4.2 Where it runs

| Tier (UI96 §6) | Host | Required at the switch? |
|---|---|---|
| A: fake | the recording kit (`mosaic-kit-fake`) under the profiles `native-linux`, `ios-phone`, `android-phone`, `windows-desktop`, `mac-desktop` and `qt-desktop` | **yes**, all six. Profile rows may be `unverified`; the count is printed |
| B: generated code against a fake, in its own language | Rust, generated by `mosaic-emit-native`, against the recording kit | **yes** |
| B | the web runtime against `dom-port`'s recording DOM and hostile DOM, with no jsdom | **yes** |
| B | Swift, Kotlin, C#, Dart, QML | no. Each arrives with its UI96 leg (bricks 9, 20, 22, 23, 24 there) |
| Real | a browser: the deployed page, through the browser adapter of `DomPort` | **yes** |
| Real | our own engine, headless on Linux (UI96 stage E1): tree, layout, scene, software pixels | **yes** |
| Real | our own engine with text and input (stages E2, E3), then in a window (E4, E5) | no. Bricks 27 and 28 are listed; the window is §7 |
| Real | iOS simulator, Android emulator | no; §7 |

The same vectors run in every row that is required, and each row must give
the same result. A vector that did not run reports `not-live`, never `pass`
(UI96 F9).

This means the first cutover is **web-first**: at the switch, the only real
device is a browser. That is honest for a piece that ships only on the web
today, but it is not yet "native apps everywhere". It is question Q1.

### 4.3 Accessibility

| # | Check |
|---|---|
| A1 | `mosaic-a11y-check` reports no finding on the screen in any required tier. |
| A2 | A committed reader transcript for the default state, an invalid value and an empty value. The field reads its label, role and value; the status line is announced when it changes. |
| A3 | Every node has a role and a name. The picture has a text alternative that states the encoded value. A screen that omits either does not compile. |
| A4 | Focus order equals reading order (UI81, UI82). No keyboard trap. |
| A5 | On the web, the roles and names read back from the recording DOM equal the semantic tree. |
| A6 | One written screen-reader script, run by a person on the deployed page and committed as an observation (UI96 brick 13's pattern). |
| A7 | Colour contrast from tokens in both themes, and text at 200%, lose no name and hide no control. If the checker for this (UI96 brick A4) does not exist at the switch, the gap is filed and the publish gate holds it. |

### 4.4 Agent control

| # | Check |
|---|---|
| G1 | Every screen vector passes when driven through `mosaic-agent`, with the same result as simulated input. |
| G2 | Under a grant that allows `SetValue` on the field, an agent sets the value and reads the new status and statistics. |
| G3 | Each of these is refused with the right reason, and each refusal has a negative control: no grant; a grant without `SetValue`; text over the cap; a stale reference; a flood past the budget. |
| G4 | Every agent action writes an audit record. With no record, there is no action (UI96 O20). |
| G5 | By default an agent reads `authored` text only. The typed value is `user` text and needs the grant to say so (UI96 O23). |

### 4.5 Responsive acceptance (PF02)

The page renders HTML, so PF02 applies to its one built route: designed at
320 CSS pixels first; no page-level horizontal overflow; wider viewports,
zoom, keyboard and touch, light and dark. A long barcode sits in a labelled,
keyboard-focusable local scroll region with visible instructions, a full-size
link and a text summary (MD03). Missing evidence is reported as missing.

### 4.6 The VER bar, to publish

The bar gates **publishing**, not each pull request (UI96 §4.1). The switch
in §4.1 may happen before the new crates are published. A crate or package is
published only when its own package-local gate passes (UI96 §12.5):

| Rung | Required of each new crate and package |
|---|---|
| E0 | `required_capabilities.json` passes the Rust capability analyzer; a full CWE weakness matrix with a test and a negative control per class |
| E1 | unit tests; line coverage well over 80%, target 95% for libraries |
| E3 | property tests for every claim in its Warrant file |
| E4 | fuzzing of every input shape |
| Faults | a fault plan: every fault it can meet has a test that ends in recovery or a typed error |
| E5 | SAT or exhaustive proof wherever the thing has a formal meaning. For this target: the Code 39 table (43 characters, finite), the ingest caps, the scene budget |
| UI | the accessibility report and the agent-parity report |
| Components | a Warrant file and a MosaicBook entry, both checked by W1 |

A rung whose tooling is not live is reported `not-live`.

---

## 5. The brick list

Sizes: **S** is under one day of agent work; **M** is one to three days;
**L** is more, and must be split. No brick here is L. Bricks aim to stay
under about 1,500 lines.

### 5.1 What exists or is in flight

These are not counted in §5.2.

| | Thing | State |
|---|---|---|
| X1 | `mosaic-semantics`, the semantic tree (UI96 brick 6) | merged, #23721 |
| X2 | `mosaic-host-vectors`, the vector format and runner (UI96 brick 1) | merged, #23722 |
| X3 | `mosaic-kit`, `mosaic-a11y-check`, `mosaic-kit-fake` (UI96 brick 7) | local branch `claude/ui96-kit-replay-1798435225`; not pushed |
| X4 | `mosaic-agent` (UI96 brick 8) | local branch `claude/ui96-agent-replay-1798435225`; not pushed |
| X5 | W1, the component contract gate and the reconciliation step on main | PR #23955, open |
| X6 | the capability analyzer gate on Mosaic crates | PR #23708, open |
| X7 | three pilot Warrant contracts: Button, SegmentedControl, Accordion | merged with #22892, under `code/specs/contracts/` |
| X8 | `dom-port`: the contract, a recording DOM and a hostile DOM (BR04 B1) | merged, #22540 |
| X9 | Rust `code39`, `barcode-layout-1d`, `paint-instructions`, `raster3d-soft`, `layout-ir`, `layout-flexbox`, `layout-to-paint` | on main; none is at the VER bar yet (UI96 §9.2) |

Bricks 3 to 10 need X3. Brick 7 needs X4. Bricks 15 to 20 need X5.

### 5.2 The bricks, in dependency order

| # | Brick | Goal | Touches | Size | Needs | Unblocks |
|---|---|---|---|---|---|---|
| 1 | Electron exit ratchet | The set of manifests that may name Electron can only shrink | `code/scripts/electron_exit_policy.py`, shards under `code/specs/data/electron-legacy/` | S | — | UI93 slices 5, 7, 9; D4 |
| 2 | Scaffold without Electron | The scaffold generator stops offering `electron-wrapper` | `code/programs/typescript/web-app-scaffold-generator` | S | 1 | D4 |
| 3 | Kit: `Text` and `Heading` | Static and bound text with a role, a level and provenance | `mosaic-kit`, `mosaic-kit-fake`, `mosaic-a11y-check`, roster in `mosaic-semantics` | S | X3 | 13, 15 |
| 4 | Kit: `Column`, `Row`, `Group` | Containers that hold children in reading order | same four crates | S | X3 | 13, 20 |
| 5 | `mosaic-text-ingest` | One place that turns run-time text into a bounded, tagged value | new crate `code/packages/rust/mosaic-text-ingest`; `mosaic-kit` uses it for `name_from_host` | S | X3 | 6, 7, 22 |
| 6 | Kit: `HostInput`, one line | A text field named by type, with a value, a cap and `SetValue` | the four kit crates | M | 3, 5 | 7, 16 |
| 7 | Agent sets text | A granted agent may pass bounded text to `SetValue` | `mosaic-agent`, `mosaic-host-vectors` | M | 6, X4 | G2, G3 |
| 8 | Kit: `Status` and `Alert` | Live regions that are announced when they change | the four kit crates | S | 3 | 17 |
| 9 | Kit: `List` and `ListItem` | Repeated rows with position and count | the four kit crates | S | 4 | 18 |
| 10 | Kit: `Picture` | A `PaintScene` leaf that cannot be built without a text alternative, under a scene budget | the four kit crates; a budget check beside `paint-instructions` | M | 4 | 12, 19 |
| 11 | Platform profiles | Lifecycle and input tables for six profiles, every row `unverified` (UI96 brick 3, widened by three desktops) | new crate `mosaic-platform-profiles` | S | X2 | 25 |
| 12 | `scene` slot and `Picture` in the roster | A layout can bind a picture to an app-supplied scene | `mosmodel-compiler`, `moslayout-compiler`, `mosaic-package-resolver` (both primitive lists) | S | 10 | 19, 23 |
| 13 | `mosaic-emit-native`, base | Generated Rust against the `Kit` for button, text, row, column (UI96 brick N1) | new crate; `mosaic-compile` | M | 3, 4 | 14 |
| 14 | `mosaic-emit-native`, widened | The same for input, status, list and picture | `mosaic-emit-native` | M | 6, 8, 9, 10, 13 | 23, 26 |
| 15 | Text atoms | `HeadingText`, `BodyText`, `CaptionText` under contract (UI95 C1) | `code/packages/mosaic/mosaic-std-foundation` | S | 3, X5 | 23 |
| 16 | `Field` and `Input` | A labelled field with helper and error text, under contract (UI95 C4, C7) | `mosaic-pkg-toolkit` | S | 6, X5 | 23 |
| 17 | `Alert` as a status line | One component for "ok" and "error" messages, under contract (UI95 C4) | `mosaic-pkg-toolkit` | S | 8, X5 | 23 |
| 18 | `RecordList` | Label and value rows, under contract (UI95 C7) | `mosaic-pkg-toolkit` | S | 9, X5 | 23 |
| 19 | `Picture` component | A framed picture with its caption and text alternative | `mosaic-std-foundation` | S | 10, 12, X5 | 23 |
| 20 | `Surface` | A panel that takes child nodes, under contract (UI95 C2; #14685) | `mosaic-std-foundation`, `mosaicbook-server` | M | 4, X5 | 23 |
| 21 | `code39` to the bar | The encoder and its layout get a Warrant file, properties, fuzzing and an exhaustive table proof | `code/packages/rust/code39`, `barcode-layout-1d` | M | — | 22 |
| 22 | `code39-mosaic-app` | The app core: one event in, slots out, no I/O | new crate `code/packages/rust/code39-mosaic-app` | M | 5, 21 | 23, 25 |
| 23 | The screen | `Code39Visualizer` as a Mosaic package: desktop and touch layouts, light and dark themes | new `code/programs/mosaic/code39-visualizer` | S | 14 to 20, 22 | 25, 31 |
| 24 | MosaicBook shows screens | App-level components, touch layouts and the Hostile group appear and are checked (#22236, #22235) | `code/programs/go/mosaicbook-server` | S | 23 | every later app |
| 25 | Screen vectors | The screen's vectors pass on the recording kit under all six profiles, by input and by agent | `mosaic-host-vectors` corpus, the screen package | S | 7, 11, 23 | 4.2, 4.4 |
| 26 | Engine, headless | Tree, layout, scene and software pixels for this roster (UI96 R1, R2) | new `mosaic-kit-native`; `layout-ir`, `layout-flexbox`, `layout-to-paint`, `raster3d-soft` | M | 14 | 27, 28 |
| 27 | Engine text | Text shaped and measured through `text-flow` (UI96 R3). Not needed for the switch | `mosaic-kit-native`, `text-flow` | M | 26 | §7 |
| 28 | Engine input and focus | Keys, focus handles and actions (UI96 R4). Not needed for the switch | `mosaic-kit-native`, `native-event-core` | M | 26 | §7 |
| 29 | Web kit on the recording DOM | The `Kit` over `DomPort` for this roster, with the ARIA mapping (UI96 brick 25; BR04 B3, B4; #22463) | `mosaic-emit-html`, a TypeScript kit package beside `dom-port` | M | 14, X8 | 30 |
| 30 | Browser adapter and the picture | The real-DOM adapter (BR04 B6); the scene drawn as inline SVG through the port | `dom-port` adapter package, `paint-vm-svg` | M | 29 | 31 |
| 31 | Static web shell | `index.html`, the generated module and the wasm core, with no bundler and no npm install | `code/programs/mosaic/code39-visualizer/host/web`, `mosaic-app-wasm` | M | 23, 30 | 32, 33 |
| 32 | PF02 acceptance | The built route passes PF02 and PF02a | the screen package's `BUILD` | S | 31 | 33 |
| 33 | The switch | Deploy from Mosaic; delete the React app; fix links | `deploy-code39.yml`, `code/programs/typescript/code39-visualizer` | S | 25, 26, 32 | D1 to D5 |
| 34 | Publish-gate files | Weakness matrix, fault plan, accessibility report and agent-parity report for each new crate and package | each new crate | M | 33 | publishing |
| 35 | Cutover report | What each tier caught and missed; gaps filed; this spec revised | this spec | S | 33 | the next target |

**Totals: 35 bricks, 20 S and 15 M, no L.** Bricks 27 and 28 are not needed
for the switch, so the switch needs 33.

Three lanes can run side by side once X3 and X5 are merged: the kit (3 to
14), the components (15 to 20), and the app core (21, 22). The hosts (26 to
31) follow brick 14.

**A note on brick 1.** UI93 slice 1 asks for "one `ci.yml` step". The standing
decision since then is no new global CI checks. So the ratchet runs as a
package-local test of the policy script, and its repository-wide pass runs in
the reconciliation step on main that PR #23955 adds. This amends UI93 slice 1.

### 5.3 Contract, showcase and tests for each brick

Every component brick has a Warrant file and a MosaicBook entry. A brick that
is not a component says "none", with the reason.

Kernel contracts follow UI95 brick W0. Their path is not fixed by UI95; this
table proposes `code/specs/contracts/mosaic-kernel-<name>/`, beside the
pilots.

| # | Warrant file | MosaicBook entry | Tests | CWE classes |
|---|---|---|---|---|
| 1 | none (a policy script) | none | unit; five negative controls from UI93 slice 1 | 1104, 829 |
| 2 | none | none | unit; a golden scaffold; a control that asks for the removed template | 1104 |
| 3 | `mosaic-kernel-text.warrant` | Kernel / Text: plain, heading levels 1 to 3, empty, 4,096 characters, right-to-left, hostile marks | unit; property (name equals drawn text); fuzz (text); fault (allocation cap) | 20, 116, 176, 400, 451 |
| 4 | `mosaic-kernel-column.warrant`, `-row`, `-group` | Kernel / Layout: empty, one child, 100 children, nested to the depth cap | unit; property (reading order equals child order); fuzz (tree shapes); fault (node budget) | 400, 674, 770 |
| 5 | `mosaic-text-ingest.warrant` (a Rust crate contract) | none (no UI) | unit; property (output never exceeds caps; idempotent); fuzz (bytes); fault (allocation); SAT on the length bounds | 20, 130, 176, 400, 838, 1284 |
| 6 | `mosaic-kernel-input.warrant` | Kernel / Input: empty, filled, at the cap, disabled, invalid, hostile text | unit; property (value is always ingested text); fuzz (edit sequences); fault (sink refuses; clock fails) | 20, 116, 400, 451, 1284 |
| 7 | none new; claims added to the `mosaic-agent` contract | Kernel / Input, "Agent" group: granted, refused, over the cap | unit; property (agent and input give equal results); fuzz (request streams); fault (audit sink fails, so no action) | 77, 285, 400, 778, 862 |
| 8 | `mosaic-kernel-status.warrant`, `-alert` | Kernel / Status: quiet, changed once, changed fast, long text | unit; property (one announcement per change); fuzz; fault (announcer refuses) | 400, 451, 799 |
| 9 | `mosaic-kernel-list.warrant` | Kernel / List: empty, one, 1,000, at the cap | unit; property (position and count are right); fuzz; fault (node budget) | 400, 770, 129 |
| 10 | `mosaic-kernel-picture.warrant` | Kernel / Picture: small, wide, empty scene, scene at the budget, non-finite coordinates | unit; property (no scene past the budget is accepted); fuzz (scenes); fault (allocation); SAT on the budget arithmetic | 20, 190, 400, 770, 1284 |
| 11 | none (data tables) | none | unit; a seeded-wrong profile must fail a vector; contradicting rows are refused | 20, 1188 |
| 12 | none (compiler change; the kernel contract is brick 10's) | none | golden per diagnostic; fuzz (the `.mil` parser stays total); a control with a misspelt slot type | 20, 674 |
| 13 | `mosaic-emit-native.warrant` | none | golden output; the generated crate compiles; the import scan (UI96 F1); the dependency scan (F12); fuzz (hostile names) | 94, 116, 400, 674 |
| 14 | claims added to brick 13's file | none | as 13, for each new primitive | 94, 116 |
| 15 | `src/HeadingText.warrant`, `BodyText.warrant`, `CaptionText.warrant` | Foundation / Text: one story per `story_*` model, plus the Hostile group | generated from the contract (UI95 §5.3); W1 gate | 116, 176, 451 |
| 16 | `src/Field.warrant`, `src/Input.warrant` | Toolkit / Field and Input: empty, filled, error, disabled, long label | generated from the contract; W1 gate; closes part of #23672 | 20, 116, 451 |
| 17 | `src/Alert.warrant` | Toolkit / Alert: ok, error, long text | generated from the contract; W1 gate | 116, 451 |
| 18 | `src/RecordList.warrant` | Toolkit / RecordList: empty, one row, grouped, ragged rows | generated from the contract; W1 gate; property (a ragged row is refused, not misread) | 129, 400, 451 |
| 19 | `src/Picture.warrant` | Foundation / Picture: with and without caption, wide, both themes | generated from the contract; W1 gate | 400, 451 |
| 20 | `src/Surface.warrant` | Foundation / Surface: empty, one child, nested | generated from the contract; W1 gate; MosaicBook compiles a child mount in isolation | 400, 674 |
| 21 | `code39.warrant`, `barcode-layout-1d.warrant` | none | unit; property (decode of encode is the input); fuzz; **exhaustive proof over the 43-character table**; fault (allocation cap on long input) | 20, 190, 400, 770 |
| 22 | `code39-mosaic-app.warrant` | none | unit; property over event sequences; fuzz (hostile payloads); fault (ingest refuses); no dependency beyond the runtime | 20, 400, 754 |
| 23 | `src/Code39Visualizer.warrant` | Apps / Code 39 Visualizer: default, empty, invalid, longest value, touch layout, dark theme | generated from the contract; W1 gate; both themes compile | 451, 1021 |
| 24 | none (tooling) | it is the showcase | Go unit tests; `--check` fails on a screen with no story and on a theme that does not compile | 22, 400 |
| 25 | none (vectors) | none | the vectors; a mutant app core must fail at least one; `not-live` for any profile that did not run | 20, 451 |
| 26 | `mosaic-kit-native.warrant` | none (MosaicBook's Paint preview can use it later) | geometry vectors; scene structure against `paint-vm-ascii`; fuzz (trees); fault (allocation, budget) | 190, 400, 770, 787 |
| 27 | claims added to brick 26's file | none | text vectors; 200% text; property (name equals drawn runs) | 176, 400 |
| 28 | claims added to brick 26's file | none | keyboard and focus vectors; the agent fault plan of UI96 §5.7 | 285, 400, 451 |
| 29 | a contract for the TypeScript kit, mirrored from the `Kit` and digest-checked | none | vectors on the recording DOM; the hostile DOM for faults; property (no markup from text) | 79, 116, 400, 1021 |
| 30 | claims added to brick 29's file | none | an adapter suite covering every `DomPort` operation; a hostile scene; property (SVG output never leaves its element) | 79, 91, 116, 400 |
| 31 | none (a shell; the wasm bridge's contract is its own crate's) | none | a load test with scripts from one origin only; a content-security-policy test; a control with an inline handler | 79, 345, 693, 829 |
| 32 | none | none | the PF02a geometry gate on the built route; a control with a forced overflow | 1021 |
| 33 | none | none | the deploy dry run; a link check; the ratchet from brick 1 | 1104 |
| 34 | none new | none | a seeded missing row in each of the four files stops publishing (UI96 brick 28) | all of the above, per crate |
| 35 | none | none | none (a report) | — |

The CWE numbers are the classes each brick's own change is expected to
touch. The full matrix for a crate is decided when that crate's publish-gate
issue is worked.

---

## 6. Gaps this target exposes

None of these issues exists yet. The titles are proposals. No issue was
created for this draft.

### 6.1 Mosaic language

| Gap | Evidence | Proposed issue title |
|---|---|---|
| No slot type for a drawing supplied by the app. `Path` (UI39) is authored geometry, and data-bound paths fail on four backends (#16926) | `code/specs/UI39-mosaic-drawing-primitive.md`; UI13's type list | `Mosaic: a scene slot type and a Picture kernel primitive for app-supplied drawings` |
| No record slot type. Rows are `list<list<text>>` read by index, which a typo in an index can pass | `RecordList.mil` | `Mosaic: record slot type (list of named, typed fields)` |
| A picture can be bound without a text alternative | UI96 F15 | `Mosaic: Picture and Image require a text alternative at compile time` |
| No way to mark a region as live in a layout | #23680: only `Text` has a role prop | `Mosaic: Status and Alert primitives with live-region semantics` |
| A text field's cap is not part of its interface | toolkit `Input.mil` (not checked for a length prop in this draft) | `Mosaic: HostInput declares a maximum length that every backend enforces` |

### 6.2 Packages for safe data ingest

| Gap | Evidence | Proposed issue title |
|---|---|---|
| Run-time text is cleaned only for accessible names | `name_from_host` in `mosaic-kit` (branch X3) | `mosaic-text-ingest: one bounded, tagged path for run-time text values` |
| An agent cannot send text | `mosaic-agent/README.md` (branch X4): "no text goes in" | `mosaic-agent: bounded text argument for SetValue, under a grant` |
| A `PaintScene` from app code has no budget | not checked for this draft beyond the crate list | `paint-instructions: a scene budget (node count, finite coordinates, total area)` |
| Every app core depends on Serde through the runtime | `mosaic-app-runtime/Cargo.toml`, `mosaic-app-wasm/Cargo.toml`; #14414 | `mosaic-app-runtime and mosaic-app-wasm: move off Serde to bounded-json` |

### 6.3 Tooling

| Gap | Evidence | Proposed issue title |
|---|---|---|
| MosaicBook has no kernel section and shows no app screen | UI19 §0; #22236 | `MosaicBook: a Kernel section, one entry per Kit primitive` |
| MosaicBook compiles the light theme only | #22279 | covered by #22279; no new issue |
| No fake profile for Windows, macOS or Qt desktops | UI96 brick 3 names three profiles | `mosaic-platform-profiles: windows-desktop, mac-desktop and qt-desktop` |
| The Mosaic web build needs React and Vite | `code/programs/mosaic/task-app/host/web/package.json`; `code/programs/typescript/visicalc` | `Mosaic web: a static shell with no bundler and no npm dependency` |
| `mosaic-compile` links Cairo for every build | the comment in `.github/workflows/mosaicbook.yml` | `mosaic-compile: do not link Cairo unless the paint backend is asked for` |
| Kernel contracts have no agreed path | UI95 §2 fixes the path for package components only | `UI95: where kernel primitive contracts live` |
| The scaffold generator still creates Electron wrappers | `web-app-scaffold-generator/src/` | `web-app-scaffold-generator: retire the electron-wrapper template` |

---

## 7. Out of scope, and what comes later

- **A real window.** Our engine on macOS, Windows and Linux (UI96 stages E4
  and E5, bricks R5 to R8b).
- **Phones.** The iOS and Android legs (UI96 bricks 9 to 13 and 20).
- **The other toolkits.** Swift, Kotlin, C#, Dart and QML kits.
- **Engram.** UI93 owns it. This spec changes one line of it (brick 1).
- **Anything with storage, files, clipboard, navigation or lifecycle.** The
  second target should be chosen to force exactly one of these, most likely
  storage, since UI93 slice 2 needs it.
- **Multi-line editing, IME, rich content.** Journal's editor and Engram's
  cards.
- **`Grid` and VisiCalc**, `todo-app`, Venture.
- **Publishing the `mosaic-pkg-*` packages** (#14014).
- **Merging toolkit and `std-controls`** (#22292). This spec uses whichever
  component exists and records the duplicate.
- **UI94's syntax migration.** The new screen is written in today's syntax and
  migrates with everything else.

A likely order after this: a second web tool with a button and storage; then
the same screen in a real window on our engine; then one Engram screen.

---

## 8. Open questions for the owner

| # | Question | Recommendation |
|---|---|---|
| Q1 | Is a web-first cutover acceptable, with our engine headless and no real native window at the switch? Or must the first cutover include one window on our engine? | Accept web-first. A window adds UI96 bricks R3 to R6, about four more M bricks, and would hide the result this target is meant to give quickly. |
| Q2 | The old page has a toggle between an SVG and a Canvas renderer. In Mosaic the host owns rendering, so the toggle has no meaning. Drop it? | Drop it, and say so in the release note. The screen then has no button, which is fine: the pilot covers buttons. |
| Q3 | Use `RecordList`'s `list<list<text>>` for the two tables now, and file the record type as a gap? Or build the record type first? | Use `RecordList` now. The record type is a language change that deserves its own spec. |
| Q4 | May the web shell use `mosaic-app-wasm` as it is, which depends on Serde, or must Serde go first? | Use it. It is an existing dependency, not a new one. The move is filed (§6.2) and the publish gate holds it. |
| Q5 | Delete the two unreleased Electron wrappers (`visicalc-electron`, `engram-electron`) with brick 1, ahead of UI93 D9's "decide after slice 7"? | Yes for `engram-electron` (already UI93 D5). Yes for `visicalc-electron` too: it is 126 lines, unreleased, and its 13 lock entries include Electron itself. |

---

## 9. What this does not claim

- That any brick's size is right. Sizes are estimates from reading, not from
  doing.
- That the web leg is as small as bricks 29 to 31 say. No Mosaic web build
  without a bundler exists today, and `DomPort` was not checked for SVG
  element creation.
- That a fake profile for Windows, macOS or Qt says anything true about those
  platforms. Every row starts `unverified`.
- That cutting over one web page replaces Electron. It builds the bricks that
  a replacement needs, on the smallest screen that needs them.
