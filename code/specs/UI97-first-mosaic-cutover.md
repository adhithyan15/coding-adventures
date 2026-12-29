# UI97 — The first Mosaic cutover: one small screen, and the bricks under it

**Status:** Accepted, 2026-12-28. The owner approved all six decisions in §8
("Approve all six"), and a seventh, Q7, on 2026-12-29. Specification only:
nothing here is implemented; the note under §4.1 describes the unmerged
branches of bricks 24 and 26. §10 records the revisions; §11 lists the bricks
as issue titles.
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
pushed branches that are not on main (§5.1). Nothing was built or run for this
spec. Where a claim was not checked, the text says so.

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
3. says exactly when that cutover is done, in two committed stages (§4);
4. lists the bricks under it, in order, each with its Warrant file, its
   MosaicBook showcase entry and its tests (§5), and records what the work
   shows to be missing (§6).

A **cutover** here means: a piece that ships today on Electron or on a
hand-written web stack is built from Mosaic components instead, on the
verified path of UI92 to UI96, and the old path for that piece is removed.

A **brick** is one small pull request with an exit test that fails before it
and passes after.

**The showcase rule.** Every brick that adds a primitive or a component adds
its MosaicBook entry **in the same pull request**. A showcase entry is never
a follow-up. This is the owner's third point above, made a rule.

---

## 2. Why cutover stalls today

Ranked by how much each one blocks. Every row has its evidence.

| # | Blocker | Evidence |
|---|---|---|
| 1 | **Nothing has ever crossed on the verified path.** Mosaic already runs products on native hosts, but through the old pipeline: generated views call each toolkit directly, and each host is written by hand. No fake can test that code. | UI96 §3.1: generated views, "Total. Every view is written against the toolkit." UI92 finding 11: 2,200 to 3,700 lines of host template per platform, written six times. |
| 2 | **The `Kit` has one operation.** The contract that generated code is meant to target knows `button` and nothing else. A screen needs text, layout, a text field, a list and a status line at least. | `mosaic-kit/README.md` on branch `claude/ui96-kit-replay-1798435225` (pushed at `09e1f39`, no pull request yet): "`Kit`: one method per kernel primitive: `button`". |
| 3 | **Apps are not built from components.** Products use raw `Host*` primitives 251 times against 22 component mounts. 34 of 61 package components reach no product. So "small tested components, then bigger apps" is not how the existing apps were made. | UI92 finding 12. |
| 4 | **Components have no contract and almost no showcase.** No package component carries a Warrant file. 48 of 61 components have only an empty story. MosaicBook's check compiles the light theme only and is not a required check. MosaicBook cannot show a kernel primitive at all: it discovers `.mil` packages only. | `code/packages/mosaic/mosaic-pkg-toolkit/src/` has no `.warrant` file. The three pilot contracts live under `code/specs/contracts/mosaic-pilot-*` (UI95 Appendix B). UI92 §3.3, finding 7 and #22279. `code/programs/go/mosaicbook-server/README.md` ("Two authoring forms are discovered"). The contract gate W1 is open as PR #23955. |
| 5 | **The language still lets mistakes through, and lacks types real screens need.** Unknown props and misspelt bindings are accepted (#22278). Expressions are pasted as text into generated code (#22273; #22332 to #22343 are open). There is no record slot type, so every multi-field list is `list<list<text>>` read by index. | UI92 findings 3, 6 and 21. `code/packages/mosaic/mosaic-pkg-toolkit/src/RecordList.mil`: "Mosaic has no record slot type yet". No `mosaic-diagnostics` or `mosaic-expr` crate exists under `code/packages/rust/`, so UI94 bricks B1 to B13 have not landed. |
| 6 | **Accessibility is uneven and no backend has an agent interface.** | #23682 (no agent interface), #23662 to #23679 (unnamed inputs, icons and tables), #23663 (HTML and Web Component output drops `a11y-role`). The agent surface exists only on branch `claude/ui96-agent-replay-1798435225` (pushed at `18f1ea9`, no pull request yet), and takes no text (§6.2). |
| 7 | **Host services that real apps need are missing or not injected.** | #23687 (no host implements clipboard), #23684 (back never reaches the app), #23685 (no pause, resume or close), #23688 (storage and the UI thread are not injected), #23178 (text input and IME on painted surfaces). |
| 8 | **Our own renderer does not exist yet as a Mosaic host, so "native" today means shipping someone else's runtime.** Compose ships a JVM, Flutter ships its engine, Qt ships Qt. The parts exist (§4.3), but nothing joins them to the `Kit`. | UI96 §3.1: "Our own engine: Nothing exists yet." UI93 §3, last column. |
| 9 | **Replacing a released Electron app needs more than UI.** Users' data must move, the window must behave, and native builds are not pinned by hash. | UI93 §5.3 (four gaps), §6 row 8 (the state file is never read by native hosts), §4 ("No Gradle verification metadata, `pubspec.lock` or NuGet lock file"). All nine UI93 slices are still to do. |
| 10 | **The web path is React, Vite and npm, and the tooling still points at Electron.** The scaffold generator offers an `electron-wrapper` template. Eleven `mosaic-*` manifests and six app cores name Serde. `typescript` itself is an npm development dependency. | `code/programs/typescript/web-app-scaffold-generator/src/` (`AppTemplate = "visualization" \| "electron-wrapper"`). `grep -l serde code/packages/rust/mosaic-*/Cargo.toml` gives 11 files; #14414 is the Serde epic. `code/packages/typescript/dom-port/package.json`. |
| 11 | **Gates that would hold the line are not merged.** | PR #23708 (capability analyzer on the Mosaic crates) and PR #23955 (W1) are open. #22276: a missing toolchain counts as a pass. |
| 12 | **Nothing Mosaic can be published.** All 22 `mosaic-pkg-*` packages are unpublished, and every Mosaic crate has an open publish-gate issue. | `ls code/packages/mosaic` (22 today; #14014 was filed when there were 19). Tracker #23655 with one issue per crate. |

Read together: the stall is not one missing feature. Blockers 1 to 4 mean
there is no small proven thing to build on, which is the owner's point. The
first cutover should therefore be chosen to force bricks for 1 to 6 into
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
| **Components** | heading and body text, a panel, a labelled text field with helper text, one button, a status line, a picture with a text alternative, a list of label and value rows |
| **Language features** | a slot type for a drawing supplied by the app; list rows with several fields |
| **Host ports** | none. The app declares no capabilities (`required_capabilities.json` is `[]`), stores nothing, opens no file and uses no clock |
| **Data ingest** | one line of text typed by a person or set by an agent, then validated against 43 allowed characters |
| **Already exists** | the logic in Rust: `code/packages/rust/code39` (316 lines) and `barcode-layout-1d`, producing a `paint-instructions` scene; a native rendering of a Code 39 scene (`code/packages/rust/paint-metal/examples/barcode_adhithya.rs`); toolkit `Button`, `Input`, `Field`, `Alert` and `RecordList`; std-foundation text components; roles `TextField`, `Status`, `Alert`, `Image`, `List` and action `SetValue` in `mosaic-semantics` |
| **Risk** | medium to high. The picture leaf is new. `code39` has no third-party dependency of its own, but it is **not** dependency-free: `barcode-layout-1d` depends on `text-native`, which pulls `cairo-rs` on Linux, the `windows` crate on Windows and CoreText on Apple systems (brick 24 removes this). The web leg of the `Kit` is unbuilt, and `DomPort` cannot create an SVG or canvas element (§5.4) |
| **Teaches** | the first screen on the `Kit`; text input and its hostile cases; live regions; an agent that types; a drawing through the Paint VM; a web build with no React, no Vite and no npm install |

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

**No smaller native candidate exists on the verified path.** The two small
native things in the repository, `code/programs/mosaic/hello-dialog-xaml` and
the Engram hosts, run on the old pipeline (blocker 1). And a "window that just
shows a button" on our own engine is not allowed as a half step: UI96 §9.3
says "A window stage does not pass without its provider", meaning the
accessibility provider. So the smallest honest native target is a whole
stage of UI96, which is why it is stage 2 here and not a rival candidate.

### 3.5 The choice: Candidate A, the Code 39 Visualizer, in two stages

Accepted by the owner on 2026-12-28 (§8, Q1).

Reasons, in order of weight:

1. **It is the smallest thing that forces the missing bricks to exist.** It
   needs exactly the next primitives after the pilot button: text, layout, a
   text field, a status line, a list and a picture.
2. **It needs no host port.** No storage, no files, no clock, no network. So
   the question it answers is clean: can a screen be built from verified
   components and run on fake hosts and real ones? Blockers 7 and 9 stay out.
3. **Its logic is already Rust, and its output is already a `PaintScene`.**
   The repository has already drawn a Code 39 scene natively
   (`paint-metal/examples/barcode_adhithya.rs`). The same scene can be drawn
   in a browser and by our own engine.
4. **It has one small, sharp ingest problem**: a line of text from a person or
   an agent. That is the right size for the first safe-ingest package.
5. **The old path can be removed completely.** React, Vite, the in-browser
   Lattice compiler and 238 lock entries go, and the planned Electron wrapper
   never gets written.

**Stage 1** is the web switch. **Stage 2**, committed in this spec, is the
same screen in a real macOS window on our own engine (§4.3). Stage 1 alone
does not show "native apps everywhere", and §4.1 says so plainly.

What neither stage proves: persistence, navigation, multi-line editing, file
dialogs, or a released Electron app moving its users. Those are §7.

**One change to the screen.** The SVG or Canvas toggle is dropped, because in
Mosaic the host owns rendering. So that an action still travels the whole new
stack, the screen keeps **one button**: "Reset to example", which sets the
field back to `CODE39-123`. A copy button was the other choice; no host
implements the clipboard (#23687).

---

## 4. Definition of done

Each row is a check that can fail. "Manual" rows are done by a person and
committed as an observation; every other row is automated.

### 4.1 Stage 1: the web switch

#### The old path is removed

| # | Check |
|---|---|
| D1 | `code/programs/typescript/code39-visualizer` is deleted, in its own commit, after one green deploy from the new build (decision Q6). Its history stays in git. |
| D2 | `deploy-code39.yml` builds the page from `code/programs/mosaic/code39-visualizer` and no longer lists any TypeScript package in its path filter. |
| D3 | The **deploy build** runs no `npm install`, `npm ci` or `npx`, and no `package-lock.json` is in its inputs (238 lock entries today). The step fails if a `node_modules` directory exists when it ends. The deployed page requests no React, no Vite runtime and no Lattice compiler. Test-only tools, such as the browser runner of brick 40, are outside D3 (decision Q2). |
| D4 | `web-app-scaffold-generator` no longer offers the `electron-wrapper` template, and the Electron exit ratchet (UI93 slice 1) is live with today's set. |
| D5 | The product record and any link to the old page point at the new one. |

#### Behaviour parity

| # | Check |
|---|---|
| P1 | A committed corpus of input values, including every allowed character, an empty value, an invalid value and the longest accepted value. For each, the Rust scene (bar positions and widths, in modules) equals the scene the TypeScript `@coding-adventures/code39` package produces. The expected values are generated from the TypeScript package once and committed, so the check outlives D1. **P1 must pass before D1.** |
| P2 | For each corpus value, the status text, the normalized value and the statistics equal the old page's. |

**The one documented divergence from P1.** On the page's path, where the
caller leaves `human_readable_text` unset and it defaults to the normalized
value, a value whose normalized form (uppercased, counted in characters) is
longer than 4096 characters is refused by the Rust layout
(`barcode-layout-1d`) with its typed `LabelTooLong` error, which `code39`
passes on as a string. The old page drew it. **Where the limit comes from.**
It reuses the Rust layout's existing label constant (`MAX_LABEL_SCALARS` in
`barcode-layout-1d`, 4096). Brick 24 applies it to the human-readable text for
the first time, in `layout_barcode_1d` right after the render settings are
checked, ahead of any layout or text work, so it holds whether or not text is
drawn. It bounds the scene size and the layout and text work for untrusted
input. `layout_code39` still normalizes and expands runs before it calls the
layout (#24237). Real Code 39 scanners read a few dozen characters. **What is tested.**
The parity corpus (brick 26) asserts both sides at 4097 characters, and
asserts exact equality at 4096. **Who decided.** The owner approved keeping
the limit on 2026-12-29. For P2, only the status text of such a value differs;
its normalized value and statistics still match.

#### Where it runs

| Tier (UI96 §6) | Host | Required for stage 1? |
|---|---|---|
| A: fake | the recording kit (`mosaic-kit-fake`) under the profiles `native-linux`, `ios-phone`, `android-phone`, `windows-desktop`, `mac-desktop` and `qt-desktop` | **yes**, all six. Profile rows may be `unverified`; the count is printed |
| B: generated code against a fake | Rust, generated by `mosaic-emit-native`, against the recording kit | **yes** |
| B | the generated web code against `dom-port`'s recording DOM and hostile DOM, with no jsdom | **yes** |
| B | Swift, Kotlin, C#, Dart, QML | no. Each arrives with its UI96 leg |
| Real | a browser: the deployed page, through the browser adapter of `DomPort` | **yes** |
| Real | our own engine, in any form | no; stage 2 |
| Real | iOS simulator, Android emulator | no; §7 |

The same vectors run in every required row, and each row must give the same
result. A vector that did not run reports `not-live`, never `pass` (UI96 F9).

**What stage 1 does not test, said plainly.** At stage 1 the only real host
is a browser, and the browser runs the TypeScript kit. **None of the Rust
`Kit` code (bricks 4 to 15) meets a real host at stage 1.** It is tested
against the recording kit only. A fake that nobody checks against the real
thing drifts (UI96 §1, point 2), so stage 2 is not optional follow-up work:
it is the first time the Rust half is checked against reality.

#### Accessibility

| # | Check | Manual? |
|---|---|---|
| A1 | `mosaic-a11y-check` reports no finding on the screen in any required tier. | no |
| A2 | A committed reader transcript for the default state, an invalid value and an empty value. The field reads its label, role and value; the status line is announced when it changes. The transcript is produced by the checker; a person reads it once and signs that it makes sense. | the reading is manual |
| A3 | Every node has a role and a name. The picture has a text alternative that states the encoded value. A screen that omits either does not compile. | no |
| A4 | Focus order equals reading order (UI81, UI82). No keyboard trap. | no |
| A5 | On the web, the roles and names read back from the recording DOM equal the semantic tree. | no |
| A6 | One written screen-reader script, run by a person on the deployed page with a real screen reader, committed as an observation (UI96 brick 13's pattern). | **manual** |
| A7 | Colour contrast computed from tokens passes in both themes, and at 200% text no name is lost and no control is hidden. Brick 16 builds this check; there is no exception. | no |

#### Agent control

| # | Check |
|---|---|
| G1 | Every screen vector passes when driven through `mosaic-agent`, with the same result as simulated input. |
| G2 | Under a grant that allows `SetValue` on the field and `Invoke` on the button, an agent sets the value, presses reset, and reads the new status and statistics. |
| G3 | Each of these is refused with the right reason, and each refusal has a negative control: no grant; a grant without `SetValue`; text over the cap; a stale reference; a flood past the budget. |
| G4 | Every agent action writes an audit record. With no record, there is no action (UI96 O20). |
| G5 | By default an agent reads `authored` text only. The typed value is `user` text and needs the grant to say so (UI96 O23). |

#### Responsive acceptance (PF02)

The page renders HTML, so PF02 applies to its one built route: designed at
320 CSS pixels first; no page-level horizontal overflow; wider viewports,
zoom, keyboard and touch, light and dark. A long barcode sits in a labelled,
keyboard-focusable local scroll region with visible instructions, a full-size
link and a text summary (MD03). Missing evidence is reported as missing.

### 4.2 The VER bar, to publish

The bar gates **publishing**, not each pull request (UI96 §4.1). The switch
may happen before the new crates are published. A crate or package is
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

### 4.3 Stage 2: the same screen in a real macOS window

Stage 2 is committed here, not deferred to another spec. It follows UI96
stages E1 to E5 on macOS for this one screen.

**Prior art in the repository.** Stage 2 does not start from nothing:

- owned windows: `code/packages/rust/window-core`, `window-appkit` and
  `window-win32`, used by the `play-*` programs under `code/programs/rust/`
  (for example `play-3d/Cargo.toml`);
- a Code 39 scene already drawn natively through the Metal paint path:
  `code/packages/rust/paint-metal/examples/barcode_adhithya.rs`;
- `objc-bridge`, `text-flow`, `text-native`, `native-event-core`,
  `layout-ir`, `layout-flexbox`, `layout-to-paint` and `raster3d-soft`.

None of these is joined to the `Kit`, and none is at the VER bar (UI96 §9.2).

| # | Check | Manual? |
|---|---|---|
| W1 | The same package and the same app core, unchanged, open in a macOS window drawn by our engine. The window comes from `window-appkit`; no toolkit view is used. | no |
| W2 | The engine's dependency closure adds no third-party crate that stage 1 did not have, other than what `window-appkit`, `objc-bridge` and CoreText already bring. The count per drawing path is printed (UI96 R1). | no |
| W3 | Every `realizable` screen vector passes in the window, with the same result as in stage 1's tiers. | no |
| W4 | Headless pixels from `raster3d-soft` match the Metal output within a stated tolerance. Before brick 49 (text), the pixel tier checks **geometry only**: boxes and bars, no glyphs. | no |
| W5 | The tree read back through NSAccessibility equals the semantic tree: role, name, value, state and actions for every node. | no |
| W6 | A person runs the stage 1 screen-reader script with VoiceOver in the window. | **manual** |
| W7 | An agent drives the windowed app through the in-process surface with the same results as G1 to G5. | no |
| W8 | The macOS lane reports `not-live` on any run where it did not execute. | no |

Windows and Linux windows, and phones, are §7.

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
| X3 | `mosaic-kit`, `mosaic-a11y-check`, `mosaic-kit-fake` (UI96 brick 7) | pushed as `claude/ui96-kit-replay-1798435225` at `09e1f39`; queued, no pull request yet |
| X4 | `mosaic-agent` (UI96 brick 8) | pushed as `claude/ui96-agent-replay-1798435225` at `18f1ea9`; queued, no pull request yet |
| X5 | W1, the component contract gate, and the reconciliation step on main builds | PR #23955, open |
| X6 | the capability analyzer gate on Mosaic crates | PR #23708, open |
| X7 | three pilot Warrant contracts: Button, SegmentedControl, Accordion | merged with #22892, under `code/specs/contracts/` |
| X8 | `dom-port`: the contract, a recording DOM and a hostile DOM (BR04 B1) | merged, #22540 |
| X9 | Rust `code39`, `barcode-layout-1d`, `paint-instructions`, `raster3d-soft`, `layout-ir`, `layout-flexbox`, `layout-to-paint`, `window-core`, `window-appkit`, `paint-metal` with its Code 39 example | on main; none is at the VER bar (UI96 §9.2) |

Brick 1 needs X5. Bricks 3 to 11 need X3. Brick 8 needs X4. Bricks 17 to 23
need X5.

### 5.2 Stage 1 bricks, in dependency order

The **Path** column separates what the switch needs from what only
publishing needs:

- **switch**: on the switch-critical path. Stage 1 cannot be called done
  without it.
- **publish**: needed to publish a crate or package, not to switch.
- **after**: follows the switch.

| # | Brick | Goal | Touches | Size | Needs | Path |
|---|---|---|---|---|---|---|
| 1 | Electron exit ratchet | The set of manifests that may name Electron can only shrink | `code/scripts/electron_exit_policy.py`, shards under `code/specs/data/electron-legacy/` | S | X5 | switch |
| 2 | Scaffold without Electron | The scaffold generator stops offering `electron-wrapper` | `code/programs/typescript/web-app-scaffold-generator` | S | 1 | switch |
| 3 | MosaicBook Kernel section | MosaicBook shows a kernel primitive from the recording kit's tree: its outline, its reader transcript and the checker's findings. First entry: the pilot button | `code/programs/go/mosaicbook-server`; a small dump tool beside `mosaic-kit-fake` | M | X3 | switch |
| 4 | Kit: `Text` and `Heading` | Static and bound text with a role, a level and provenance | `mosaic-kit`, `mosaic-kit-fake`, `mosaic-a11y-check`, roster in `mosaic-semantics` | S | 3 | switch |
| 5 | Kit: `Column`, `Row`, `Group` | Containers that hold children in reading order | same four crates | S | 3 | switch |
| 6 | `mosaic-text-ingest` | One place that turns run-time text into a bounded, tagged value | new crate `code/packages/rust/mosaic-text-ingest`; `mosaic-kit` uses it for `name_from_host` | S | X3 | switch |
| 7 | Kit: `HostInput`, one line | A text field named by type, with a value, a cap and `SetValue` | the four kit crates | M | 4, 6 | switch |
| 8 | Agent sets text | A granted agent may pass bounded text to `SetValue` | `mosaic-agent`, `mosaic-host-vectors` | M | 7, X4 | switch |
| 9 | Kit: `Status` and `Alert` | Live regions that are announced when they change | the four kit crates | S | 4 | switch |
| 10 | Kit: `List` and `ListItem` | Repeated rows with position and count | the four kit crates | S | 5 | switch |
| 11 | Kit: `Picture` | A scene leaf made of filled rectangles, which cannot be built without a text alternative, under a scene budget | the four kit crates; a budget check beside `paint-instructions` | M | 5 | switch |
| 12 | Platform profiles | Lifecycle and input tables for six profiles, every row `unverified` (UI96 brick 3, widened by three desktops) | new crate `mosaic-platform-profiles` | S | X2 | switch |
| 13 | `scene` slot and `Picture` in the roster | A layout can bind a picture to an app-supplied scene | `mosmodel-compiler`, `moslayout-compiler`, `mosaic-package-resolver` (both primitive lists) | S | 11 | switch |
| 14 | `mosaic-emit-native`, base | Generated Rust against the `Kit` for button, text, row, column (UI96 brick N1) | new crate; `mosaic-compile` | M | 4, 5 | switch |
| 15 | `mosaic-emit-native`, widened | The same for input, status, list and picture | `mosaic-emit-native` | M | 7, 9, 10, 11, 14 | switch |
| 16 | Checker: contrast and large text | Contrast from tokens in both themes; at 200% text no name is lost and no control hidden (part of UI96 brick A4) | `mosaic-a11y-check`, `mosstyle-compiler` token output | M | 4 | switch |
| 17 | Text atoms | `HeadingText`, `BodyText`, `CaptionText` under contract (UI95 C1) | `code/packages/mosaic/mosaic-std-foundation` | S | 4, X5 | switch |
| 18 | `Button` | The pilot contract moves into the package (UI95 C3) | `mosaic-pkg-toolkit` | S | X5, X7 | switch |
| 19 | `Field` and `Input` | A labelled field with helper and error text, under contract (UI95 C4, C7) | `mosaic-pkg-toolkit` | S | 7, X5 | switch |
| 20 | `Alert` as a status line | One component for "ok" and "error" messages, under contract (UI95 C4) | `mosaic-pkg-toolkit` | S | 9, X5 | switch |
| 21 | `RecordList` | Label and value rows, under contract (UI95 C7) | `mosaic-pkg-toolkit` | S | 10, X5 | switch |
| 22 | `Picture` component | A framed picture with its caption and text alternative | `mosaic-std-foundation` | S | 11, 13, X5 | switch |
| 23 | `Surface` | A panel that takes child nodes, under contract (UI95 C2; #14685) | `mosaic-std-foundation`, `mosaicbook-server` | M | 5, X5 | switch |
| 24 | Inject the text measurer | `barcode-layout-1d` takes its font resolver as a parameter everywhere and no longer depends on `text-native`. The entry point `project_scene_v1_with_resolver_probe` already exists. It also applies the existing 4096-character label constant to the human-readable text, up front, so the limit holds even when no label is drawn (section 4.1). **The brick confirms a `wasm32-unknown-unknown` build of `code39`** | `code/packages/rust/barcode-layout-1d`, `code39`, their callers | M | — | switch |
| 25 | `code39` to the bar | The encoder and its layout get a Warrant file, properties, fuzzing and an exhaustive table proof | `code39`, `barcode-layout-1d` | M | 24 | publish |
| 26 | Parity corpus | P1 and P2: expected scenes and texts generated once from the TypeScript package and committed; the Rust side must equal them, except the values over 4096 characters named in section 4.1 | `code39` tests; a one-off generator kept under `code/specs/data/ui97-parity/` | S | 24 | switch |
| 27 | A Serde-free core seam | An app core can be written with no Serde: events in and slots out as `bounded-json` values, with a thin adapter to today's runtime kept outside the core | `mosaic-app-runtime` or a small new crate beside it; `bounded-json` | M | — | switch |
| 28 | `code39-mosaic-app` | The app core: two events in (value changed, reset), slots out, no I/O, no Serde | new crate `code/packages/rust/code39-mosaic-app` | M | 6, 24, 27 | switch |
| 29 | MosaicBook shows screens | App-level components, touch layouts and the Hostile group appear and are checked (#22236, #22235) | `mosaicbook-server` | S | 3 | switch |
| 30 | The screen | `Code39Visualizer` as a Mosaic package: desktop and touch layouts, light and dark themes, with its MosaicBook entry | new `code/programs/mosaic/code39-visualizer` | S | 15 to 23, 28, 29 | switch |
| 31 | Screen vectors | The screen's vectors pass on the recording kit under all six profiles, by input and by agent | `mosaic-host-vectors` corpus, the screen package | S | 8, 12, 30 | switch |
| 32 | TypeScript kit contract | The `Kit` mirrored in TypeScript, digest-checked against the Rust contract (UI96 brick 5's pattern), with a recording kit | new `code/packages/typescript/mosaic-kit`, `mosaic-kit-fake` | M | 15 | switch |
| 33 | Kit over `DomPort` | Text, layout, button, input, status and list built node by node through the port, with the ARIA mapping. No markup is set, so BR04 B2 is not needed (§5.4) | new `code/packages/typescript/mosaic-kit-dom`; `dom-port` | M | 32, X8 | switch |
| 34 | Picture as HTML boxes | Each bar is a positioned `div` sized through `setStyleText`, under a box budget, inside one element that carries the text alternative | `mosaic-kit-dom` | M | 33 | switch |
| 35 | `mosaic-emit-web` | A printer that writes generated code against the TypeScript kit and imports nothing else (UI96 F1) | new crate `code/packages/rust/mosaic-emit-web`; `mosaic-compile` | M | 32 | switch |
| 36 | The scene on the wire | The bars cross the `mosaic-app-wasm` JSON wire as a bounded list of rectangles, decoded by a bounded parser | `code39-mosaic-app`, `mosaic-kit-dom` | S | 28, 34 | switch |
| 37 | JavaScript without npm | The deploy build makes browser-ready modules with no npm step: generated code is emitted as plain ES modules, and the kit's JavaScript is a committed, drift-checked build output (decision Q2) | `mosaic-emit-web`, the three TypeScript kit packages, their `BUILD` files | M | 33, 35 | switch |
| 38 | Browser adapter | `DomPort` over a real DOM, at the application boundary (BR04 B6, #22466) | new adapter package beside `dom-port` | M | X8 | switch |
| 39 | Static web shell | `index.html`, the modules and the wasm core, with a content security policy and no bundler | `code/programs/mosaic/code39-visualizer/host/web` | M | 30, 36, 37, 38 | switch |
| 40 | Browser lane | The screen vectors and the PF02a geometry gate run against the built page in a real browser, with one pinned, test-only Playwright, reused (decision Q2) | the screen package's tests | M | 39 | switch |
| 41 | PF02 acceptance | The built route passes PF02 and PF02a | the screen package's `BUILD` | S | 40 | switch |
| 42 | The switch | Deploy from Mosaic at the same URL; then delete the React app in its own commit; fix links | `deploy-code39.yml`, `code/programs/typescript/code39-visualizer` | S | 2, 26, 31, 41 | switch |
| 43 | Publish-gate files | Weakness matrix, fault plan, accessibility report and agent-parity report for each new crate and package | each new crate | M | 42 | publish |
| 44 | Stage 1 report | What each tier caught and missed; gaps filed; this spec revised | this spec | S | 42 | after |

**Stage 1: 44 bricks, 23 S and 21 M, no L. 41 are switch-critical**; bricks
25 and 43 are publish-gate work and 44 follows the switch.

Lanes that can run side by side once X3 and X5 are merged: the kit (4 to
16), the components (17 to 23), the app core (24 to 28) and, after brick 15,
the web leg (32 to 40).

**A note on brick 1.** UI93 slice 1 asks for "one `ci.yml` step". The standing
decision since then is no new global CI checks. So the ratchet runs as a
package-local test of the policy script, and its repository-wide pass runs in
the reconciliation step on main builds that PR #23955 adds. That is why brick
1 needs X5, and it amends UI93 slice 1. The owner decided that a main-only
reconciliation step is not a global check (decision Q5).

### 5.3 Stage 2 bricks

| # | Brick | Goal | Touches | Size | Needs | Path |
|---|---|---|---|---|---|---|
| 45 | Engine inventory | For each engine crate: what it covers, its third-party dependencies, its gaps against the `Kit` and the bar (UI96 R1) | UI96 §9.2 | S | — | stage 2 |
| 46 | Layout crates toward the bar | `layout-ir`, `layout-flexbox` and `layout-to-paint` gain the bar items this roster uses; the rest is filed (UI96 R1b) | those three crates | M | 45 | stage 2 |
| 47 | Engine: tree and layout | `mosaic-kit-native` builds the semantic tree and lays this roster out, headless (UI96 R2, first half) | new `code/packages/rust/mosaic-kit-native` | M | 15, 46 | stage 2 |
| 48 | Engine: scene and software pixels | The laid-out tree becomes a scene drawn by `raster3d-soft`. **Geometry only: no text is drawn until brick 49** (UI96 R2, second half) | `mosaic-kit-native`, `raster3d-soft` | M | 47 | stage 2 |
| 49 | Engine: text | Text shaped and measured through `text-flow` and `text-native`, injected (UI96 R3) | `mosaic-kit-native`, `text-flow` | M | 48 | stage 2 |
| 50 | Engine: input and focus | Keys, focus handles and actions over `native-event-core` (UI96 R4) | `mosaic-kit-native` | M | 48 | stage 2 |
| 51 | Metal drawing | The scene drawn through the Metal paint path, compared with the software pixels (UI96 R5). `paint-metal`'s Code 39 example is the starting point | `mosaic-kit-native`, `paint-metal` | M | 49, 50 | stage 2 |
| 52 | The window | The engine draws into a `window-appkit` window and takes its input (UI96 R6, first third). It is not shown to a user until brick 53 passes | `mosaic-kit-native`, `window-appkit`, a program under `code/programs/rust/` | M | 51 | stage 2 |
| 53 | NSAccessibility provider | The semantic tree is exposed through NSAccessibility over `objc-bridge`; the tree read back equals it (UI96 R6, second third) | `mosaic-kit-native`, `objc-bridge` | M | 52 | stage 2 |
| 54 | VoiceOver and the agent in the window | A person runs the script with VoiceOver; the agent surface drives the windowed app (UI96 R6, last third) | observations under the screen package | S | 53 | stage 2 |
| 55 | Stage 2 report | What the fakes missed that the window showed; the Rust `Kit` findings; this spec and UI96 §11.3 revised | this spec | S | 54 | stage 2 |

**Stage 2: 11 bricks, 3 S and 8 M, no L.**

Bricks 49 and 50 are UI96 R3 and R4. Any real window needs them, so they are
not an extra cost of choosing a window early. The cost that a window adds on
top of them is bricks 51 to 54: three M and one S. Bricks 45 to 48 can start
as soon as brick 15 lands, alongside the web leg.

**Both stages: 55 bricks, 26 S and 29 M.**

### 5.4 Why the web leg looks like this

Four facts shaped bricks 32 to 40. Each was a mistake in the first draft.

1. **`DomPort` creates HTML elements only.**
   `code/packages/typescript/dom-port/src/port.ts` says "Every element this
   port creates is in the HTML namespace", refuses `data:` URLs in URL
   attributes, and has no canvas operation. `paint-vm-svg` produces an SVG
   string meant to be set as markup. So a barcode cannot be an inline SVG, an
   image with a `data:` URL, or a canvas through the port as it stands. The
   picture is therefore **positioned HTML boxes**, styled through
   `setStyleText` (brick 34). A barcode is only rectangles, so nothing is
   lost. A reviewed SVG subset inside `DomPort` would be a security redesign
   of the port, size L, and is §7.
2. **BR04's emitter bricks are not ready.** B3 and B4 need B2 (#22462, open).
   #22463 and #22464 are closed and their contents are not cited here. So the
   web leg does not change `mosaic-emit-html`. It adds a new printer
   (brick 35) that builds nodes one by one and never sets markup, which is
   where BR04 B7 is heading anyway.
3. **`typescript` is an npm package.** D3 is only true if the deploy build
   needs no compiler from npm. So the kit's JavaScript is a committed,
   drift-checked build output (brick 37, decision Q2).
4. **Only three places have a browser runner.** Playwright is present in
   `code/programs/typescript/todo-app`,
   `code/programs/typescript/visicalc/release-tests` and `code/sites/blog`.
   Brick 40 reuses one pinned Playwright, test-only, and adds no other
   runner (decision Q2).

### 5.5 Contract, showcase and tests for each brick

Every primitive and component brick has a Warrant file and a MosaicBook
entry, both landing in that brick. A brick that is neither says "none".

Kernel contracts follow UI95 brick W0. Their path is not fixed by UI95; this
table proposes `code/specs/contracts/mosaic-kernel-<name>/`, beside the
pilots.

| # | Warrant file | MosaicBook entry | Tests | CWE classes |
|---|---|---|---|---|
| 1 | none (a policy script) | none | unit; five negative controls from UI93 slice 1 | 1104, 829 |
| 2 | none | none | unit; a golden scaffold; a control that asks for the removed template | 1104 |
| 3 | none (tooling) | **Kernel / Button**: enabled, disabled, long name, hostile name | Go unit tests; `--check` fails on a primitive in the roster with no entry; a hostile dump file is a typed error | 20, 22, 79, 400 |
| 4 | `mosaic-kernel-text.warrant` | Kernel / Text: plain, heading levels 1 to 3, empty, 4,096 characters, right-to-left, hostile marks | unit; property (name equals drawn text); fuzz (text); fault (allocation cap) | 20, 116, 176, 400, 451 |
| 5 | `mosaic-kernel-column.warrant`, `-row`, `-group` | Kernel / Layout: empty, one child, 100 children, nested to the depth cap | unit; property (reading order equals child order); fuzz (tree shapes); fault (node budget) | 400, 674, 770 |
| 6 | `mosaic-text-ingest.warrant` (a Rust crate contract) | none (no UI) | unit; property (output never exceeds caps; idempotent); fuzz (bytes); fault (allocation); SAT on the length bounds | 20, 130, 176, 400, 838, 1284 |
| 7 | `mosaic-kernel-input.warrant` | Kernel / Input: empty, filled, at the cap, disabled, invalid, hostile text | unit; property (value is always ingested text); fuzz (edit sequences); fault (sink refuses; clock fails) | 20, 116, 400, 451, 1284 |
| 8 | none new; claims added to the `mosaic-agent` contract | Kernel / Input, "Agent" group: granted, refused, over the cap | unit; property (agent and input give equal results); fuzz (request streams); fault (audit sink fails, so no action) | 77, 285, 400, 778, 862 |
| 9 | `mosaic-kernel-status.warrant`, `-alert` | Kernel / Status: quiet, changed once, changed fast, long text | unit; property (one announcement per change); fuzz; fault (announcer refuses) | 400, 451, 799 |
| 10 | `mosaic-kernel-list.warrant` | Kernel / List: empty, one, 1,000, at the cap | unit; property (position and count are right); fuzz; fault (node budget) | 129, 400, 770 |
| 11 | `mosaic-kernel-picture.warrant` | Kernel / Picture: small, wide, empty scene, scene at the budget, non-finite coordinates | unit; property (no scene past the budget is accepted); fuzz (scenes); fault (allocation); SAT on the budget arithmetic | 20, 190, 400, 770, 1284 |
| 12 | none (data tables) | none | unit; a seeded-wrong profile must fail a vector; contradicting rows are refused | 20, 1188 |
| 13 | none (compiler change; the kernel contract is brick 11's) | none | golden per diagnostic; fuzz (the `.mil` parser stays total); a control with a misspelt slot type | 20, 674 |
| 14 | `mosaic-emit-native.warrant` | none | golden output; the generated crate compiles; the import scan (UI96 F1); the dependency scan (F12); fuzz (hostile names) | 94, 116, 400, 674 |
| 15 | claims added to brick 14's file | none | as 14, for each new primitive | 94, 116 |
| 16 | claims added to the `mosaic-a11y-check` contract | Kernel / Text and Kernel / Input gain a "200% text" and a "dark theme" story | unit; a failing fixture per check; property (contrast is symmetric and within range); exhaustive over the token palette | 190, 451 |
| 17 | `src/HeadingText.warrant`, `BodyText.warrant`, `CaptionText.warrant` | Foundation / Text: one story per `story_*` model, plus the Hostile group | generated from the contract (UI95 §5.3); W1 gate | 116, 176, 451 |
| 18 | `src/Button.warrant` (from the pilot) | Toolkit / Button: the pilot's stories | generated from the contract; W1 gate | 116, 451 |
| 19 | `src/Field.warrant`, `src/Input.warrant` | Toolkit / Field and Input: empty, filled, error, disabled, long label | generated from the contract; W1 gate; closes part of #23672 | 20, 116, 451 |
| 20 | `src/Alert.warrant` | Toolkit / Alert: ok, error, long text | generated from the contract; W1 gate | 116, 451 |
| 21 | `src/RecordList.warrant` | Toolkit / RecordList: empty, one row, grouped, ragged rows | generated from the contract; W1 gate; property (a ragged row is refused, not misread) | 129, 400, 451 |
| 22 | `src/Picture.warrant` | Foundation / Picture: with and without caption, wide, both themes | generated from the contract; W1 gate | 400, 451 |
| 23 | `src/Surface.warrant` | Foundation / Surface: empty, one child, nested | generated from the contract; W1 gate; MosaicBook compiles a child mount in isolation | 400, 674 |
| 24 | none new (the contract is brick 25's) | none | unit; a resolver that refuses, as a fault; the dependency scan shows no `text-native`; the wasm32 build | 400, 1104 |
| 25 | `code39.warrant`, `barcode-layout-1d.warrant` | none | unit; property (decode of encode is the input); fuzz; **exhaustive proof over the 43-character table**; fault (allocation cap on long input) | 20, 190, 400, 770 |
| 26 | none | none | the corpus itself; a control with one bar moved | 20 |
| 27 | a contract for the seam | none | unit; property (decode of encode); fuzz (bytes); fault (a truncated or oversized payload is a typed error) | 20, 400, 502, 770 |
| 28 | `code39-mosaic-app.warrant` | none | unit; property over event sequences; fuzz (hostile payloads); fault (ingest refuses); the dependency scan shows no Serde | 20, 400, 754 |
| 29 | none (tooling) | it is the showcase | Go unit tests; `--check` fails on a screen with no story and on a theme that does not compile | 22, 400 |
| 30 | `src/Code39Visualizer.warrant` | Apps / Code 39 Visualizer: default, empty, invalid, longest value, touch layout, dark theme | generated from the contract; W1 gate; both themes compile | 451, 1021 |
| 31 | none (vectors) | none | the vectors; a mutant app core must fail at least one; `not-live` for any profile that did not run | 20, 451 |
| 32 | the TypeScript mirror, digest-checked | none | the Rust button, text and input vectors replayed on the TypeScript recording kit; editing one side without the other fails | 20, 345 |
| 33 | a contract for the DOM kit | none | vectors on the recording DOM; the hostile DOM for faults; property (text never becomes markup) | 79, 116, 400, 1021 |
| 34 | claims added to brick 33's file | Kernel / Picture gains a "Web" story | unit; property (no box outside the frame; box count within budget); a hostile scene; fuzz (style text never leaves its declaration) | 79, 116, 400, 770 |
| 35 | `mosaic-emit-web.warrant` | none | golden output; the import scan; fuzz (hostile names); the generated module loads against the recording kit | 79, 94, 116, 400 |
| 36 | claims added to bricks 28 and 33 | none | property (decode of encode); fuzz (bytes); fault (truncated, oversized, non-finite) | 20, 400, 502, 1284 |
| 37 | none | none | a drift check that fails when committed JavaScript does not match its source; a build run with npm removed from the path | 494, 829, 1104 |
| 38 | claims added to the `dom-port` contract | none | an adapter suite covering every `DomPort` operation, in a real browser | 79, 116, 1021 |
| 39 | none (a shell) | none | scripts from one origin only; a content-security-policy test; a control with an inline handler | 79, 345, 693, 829 |
| 40 | none | none | the screen vectors in a real browser; a control vector that must fail; `not-live` when the runner is missing | 451, 1104 |
| 41 | none | none | the PF02a geometry gate on the built route; a control with a forced overflow | 1021 |
| 42 | none | none | the deploy dry run; a link check; the ratchet from brick 1; P1 and P2 green first | 1104 |
| 43 | none new | none | a seeded missing row in each of the four files stops publishing (UI96 brick 28) | all of the above, per crate |
| 44 | none | none | none (a report) | — |
| 45 | none | none | none (an inventory, checked into UI96 §9.2) | — |
| 46 | a Warrant file per crate, begun | none | per crate: unit, property (layout invariants), fuzz (tree shapes), fault (budget) | 190, 400, 674, 770 |
| 47 | `mosaic-kit-native.warrant` | MosaicBook's Paint preview may use it later | geometry vectors; fuzz (trees); fault (allocation, budget) | 190, 400, 770 |
| 48 | claims added to brick 47's file | none | scene structure against `paint-vm-ascii`; pixel vectors, geometry only | 190, 400, 787 |
| 49 | claims added to brick 47's file | none | text vectors; 200% text; property (name equals drawn runs) | 176, 400 |
| 50 | claims added to brick 47's file | none | keyboard and focus vectors; the agent fault plan of UI96 §5.7 | 285, 400, 451 |
| 51 | claims added to brick 47's file | none | pixel comparison with a stated tolerance; a control with one bar moved | 400, 787 |
| 52 | none new | none | the `realizable` vectors in a window; a hung window is a typed failure | 400, 451 |
| 53 | a mapping table, checked for completeness | none | the read-back equals the tree; a role with no row fails; a recording fake of the provider | 200, 451 |
| 54 | none | none | the observation is committed; agent vectors in the window | 285, 778 |
| 55 | none | none | none (a report) | — |

The CWE numbers are the classes each brick's own change is expected to
touch. The full matrix for a crate is decided when that crate's publish-gate
issue is worked.

---

## 6. Gaps this target exposes

None of these issues exists yet. The titles are proposals, repeated in §11.
No issue was created for this spec.

### 6.1 Mosaic language

| Gap | Evidence | Proposed issue title |
|---|---|---|
| No slot type for a drawing supplied by the app. `Path` (UI39) is authored geometry, and data-bound paths fail on four backends (#16926) | `code/specs/UI39-mosaic-drawing-primitive.md`; UI13's type list | `Mosaic: a scene slot type and a Picture kernel primitive for app-supplied drawings` |
| No record slot type. Rows are `list<list<text>>` read by index, which a typo in an index can pass | `RecordList.mil` | `Mosaic: record slot type (list of named, typed fields)` |
| A picture can be bound without a text alternative | UI96 F15 | `Mosaic: Picture and Image require a text alternative at compile time` |
| No way to mark a region as live in a layout | #23680: only `Text` has a role prop | `Mosaic: Status and Alert primitives with live-region semantics` |
| A text field's cap is not part of its interface | `mosaic-pkg-toolkit/src/Input.mil` (not checked for a length slot in this draft) | `Mosaic: HostInput declares a maximum length that every backend enforces` |

### 6.2 Packages for safe data ingest

| Gap | Evidence | Proposed issue title |
|---|---|---|
| Run-time text is cleaned only for accessible names | `name_from_host` in `mosaic-kit` (X3) | `mosaic-text-ingest: one bounded, tagged path for run-time text values` |
| An agent cannot send text | `mosaic-agent/README.md` (X4): "no text goes in" | `mosaic-agent: bounded text argument for SetValue, under a grant` |
| A `PaintScene` from app code has no budget | not checked for this draft beyond the crate list | `paint-instructions: a scene budget (node count, finite coordinates, total area)` |
| `barcode-layout-1d` pulls a native text stack into every user | its `Cargo.toml` names `text-native` | `barcode-layout-1d: take the font resolver as a parameter; drop text-native` |
| Every app core names Serde, through the runtime and directly | `mosaic-app-runtime/Cargo.toml`, `mosaic-app-wasm/Cargo.toml`, six `*-mosaic-app/Cargo.toml`; #14414 | `mosaic-app-runtime: a Serde-free core seam over bounded-json` |
| A drawing has no safe path into a browser | `dom-port/src/port.ts` | `DomPort: a reviewed SVG subset for app-supplied drawings (security design)` |

### 6.3 Tooling

| Gap | Evidence | Proposed issue title |
|---|---|---|
| MosaicBook cannot show a kernel primitive or an app screen | `mosaicbook-server/README.md`; #22236 | `MosaicBook: a Kernel section rendered from the recording kit, one entry per Kit primitive` |
| MosaicBook compiles the light theme only | #22279 | covered by #22279; no new issue |
| No fake profile for Windows, macOS or Qt desktops | UI96 brick 3 names three profiles | `mosaic-platform-profiles: windows-desktop, mac-desktop and qt-desktop` |
| The Mosaic web build needs React, Vite and npm | `code/programs/mosaic/task-app/host/web/package.json`; `code/programs/typescript/visicalc/package.json` | `Mosaic web: a static shell with no bundler and no npm install` |
| No repository-owned way from TypeScript to JavaScript | `typescript` in `dom-port/package.json` | `TypeScript packages: a browser build that needs no npm compiler` |
| No shared browser runner | Playwright in three unrelated places | `Browser tests: one pinned, test-only runner shared by every package` |
| `mosaic-compile` links Cairo for every build | the comment in `.github/workflows/mosaicbook.yml` | `mosaic-compile: do not link Cairo unless the paint backend is asked for` |
| Kernel contracts have no agreed path | UI95 §2 fixes the path for package components only | `UI95: where kernel primitive contracts live` |
| The scaffold generator still creates Electron wrappers | `web-app-scaffold-generator/src/` | `web-app-scaffold-generator: retire the electron-wrapper template` |

---

## 7. Out of scope, and what comes later

- **Windows and Linux windows.** UI96 bricks R7, R8a and R8b.
- **Phones.** The iOS and Android legs (UI96 bricks 9 to 13 and 20).
- **The other toolkits.** Swift, Kotlin, C#, Dart and QML kits.
- **SVG or canvas through `DomPort`.** A security redesign of the port,
  size L, with its own spec.
- **Barcode text labels.** The old page already turns them off
  (`includeHumanReadableText: false` in `App.tsx`). Scenes here are
  rectangles only (decision Q3).
- **Engram.** UI93 owns it. This spec changes one line of it (brick 1).
- **Anything with storage, files, clipboard, navigation or lifecycle.** The
  second target should be chosen to force exactly one of these, most likely
  storage, since UI93 slice 2 needs it.
- **Multi-line editing, IME, rich content.** Journal's editor and Engram's
  cards.
- **`Grid` and VisiCalc**, `todo-app`, Venture.
- **The two unreleased Electron wrappers.** `engram-electron` goes by UI93
  D5; `visicalc-electron` stays frozen under UI93 D9. Brick 1 only stops the
  set from growing.
- **Publishing the `mosaic-pkg-*` packages** (#14014).
- **Merging toolkit and `std-controls`** (#22292). This spec uses whichever
  component exists and records the duplicate.
- **The record slot type.** The two tables use `RecordList`'s
  `list<list<text>>` and the gap is filed (§6.1).
- **UI94's syntax migration.** The new screen is written in today's syntax and
  migrates with everything else.

---

## 8. Decisions (owner, 2026-12-28 and 2026-12-29)

The owner approved all six recommendations Q1 to Q6 on 2026-12-28 ("Approve
all six"), and decided Q7 on 2026-12-29. Each row is now a decision.

| # | Decided | Consequence for the bricks |
|---|---|---|
| Q1 | **The web switch goes first, and stage 2 is committed behind it.** The switch does not wait for the macOS window. | Stage 1 is done at brick 42. Engine bricks 45 to 48 start in parallel as soon as brick 15 lands. Stage 2 (bricks 45 to 55) is owed, not optional: it is the first real host for the Rust `Kit`. |
| Q2 | **"Zero npm" means the deploy build and the deployed page.** The kit's JavaScript is a committed, drift-checked build output, and one pinned, test-only Playwright is reused for the browser lane. | D3 is checked on the deploy build only. Brick 37 commits the JavaScript and checks drift. Brick 40 reuses an existing Playwright and adds no runner. A repository-owned type stripper and browser driver stay as filed gaps (§6.3). |
| Q3 | **The barcode on the web is positioned HTML boxes, with no text labels.** | Brick 34 draws through `setStyleText`. Scenes are rectangles only (bricks 11, 36). An SVG subset in `DomPort` is a later security redesign, size L, with its own spec (§7). |
| Q4 | **`code39-mosaic-app` is the first Serde-free app core**, over `bounded-json`. | Brick 27 builds the seam and brick 28 uses it. Brick 28's dependency scan must show no Serde. |
| Q5 | **A main-only reconciliation step is not a global CI check.** | Brick 1's repository-wide pass runs in the reconciliation step that PR #23955 adds, so brick 1 needs X5. No `ci.yml` step is added, which amends UI93 slice 1. |
| Q6 | **The page keeps its GitHub Pages URL. Rollback is reverting the deploy commit.** The React app is deleted only after one green deploy from the new build. | Brick 42 is two commits: the deploy change, then the deletion (D1). P1 and P2 must be green before the second. |
| Q7 | **Keep the 4096-character limit as the one documented divergence from P1.** | See section 4.1. Brick 26 asserts both sides at 4097 and exact equality at 4096. |

Decided in the text and not asked: the screen drops the renderer toggle and
keeps one "Reset to example" button (§3.5); the two tables use `RecordList`
and the record slot type is filed as a gap (§6.1); the two unreleased
Electron wrappers stay under UI93's decisions D5 and D9 (§7).

---

## 9. What this does not claim

- That any brick's size is right. Sizes are estimates from reading, not from
  doing. The web leg (bricks 32 to 40) and the engine (45 to 54) are the
  least certain.
- That bricks 49 to 53 are M. UI96 sizes R3 to R6 as M each; R6 is split in
  three here because a window, an accessibility provider and a VoiceOver run
  are three different kinds of work.
- That a fake profile for Windows, macOS or Qt says anything true about those
  platforms. Every row starts `unverified`.
- That stage 1 tests the Rust `Kit` against anything real. It does not
  (§4.1).
- That cutting over one web page replaces Electron. It builds the bricks that
  a replacement needs, on the smallest screen that needs them.

---

## 10. Revision record

**2026-12-28, after an independent plan check of the first draft
(`10ef6a29556`).** What changed, and why:

| Change | Why |
|---|---|
| The picture on the web is HTML boxes, not inline SVG | `DomPort` creates HTML-namespace elements only, refuses `data:` URLs and has no canvas |
| Stage 2, a macOS window, is committed here with its own done rows; R6 is split in three | the first draft priced a window wrongly and left the Rust `Kit` untested against any real host |
| A brick injects the text measurer into `barcode-layout-1d` | `code39` reaches `cairo-rs`, the `windows` crate or CoreText through `text-native` |
| A MosaicBook Kernel section comes before the first primitive; the screen showcase comes before the screen | every primitive must land with its showcase entry, and MosaicBook discovers `.mil` packages only |
| D3 has a check that can fail; bricks for JavaScript without npm, the scene on the wire and the browser lane | "zero npm" was not verifiable as written |
| The web leg is nine bricks, on a new printer | BR04 B3 and B4 wait on B2 (#22462); the old brick touched `mosaic-emit-html` without saying so |
| The headless engine is four bricks, with UI96 R1 and R1b first, and moved to stage 2 | it was one brick of size L, and a headless engine is not a real host |
| A Serde-free core seam | the app core would have been a seventh Serde user |
| One button is kept | so an action-dispatch path runs on the new stack |
| A parity corpus runs before the old app is deleted | nothing compared the new output with the old |
| A7 has no exception; A2 and A6 are marked manual | an escape hatch in a done row is not a done row |
| Brick 1 needs X5 | the reconciliation step it uses is added by PR #23955 |
| Facts corrected: X3 and X4 are pushed; 22 `mosaic-pkg-*` packages; 11 manifests name Serde | stale in the first draft |

**2026-12-29, owner decision.** What changed, and why:

| Change | Why |
|---|---|
| Recorded the 4096-character divergence from P1 (owner decision) | the owner kept the limit; P1 and P2 need the one carve-out stated (section 4.1) |

---

## 11. Tracking

No issue was created for this spec. These are the titles to file, one per
brick, then one per gap of §6. Each brick issue should carry the `mosaic`
label and its size, and link back to this spec.

### 11.1 Bricks

| Issue title | Size | Path |
|---|---|---|
| `UI97 brick 1: Electron exit ratchet` | S | switch |
| `UI97 brick 2: Scaffold without Electron` | S | switch |
| `UI97 brick 3: MosaicBook Kernel section` | M | switch |
| `UI97 brick 4: Kit: Text and Heading` | S | switch |
| `UI97 brick 5: Kit: Column, Row, Group` | S | switch |
| `UI97 brick 6: mosaic-text-ingest` | S | switch |
| `UI97 brick 7: Kit: HostInput, one line` | M | switch |
| `UI97 brick 8: Agent sets text` | M | switch |
| `UI97 brick 9: Kit: Status and Alert` | S | switch |
| `UI97 brick 10: Kit: List and ListItem` | S | switch |
| `UI97 brick 11: Kit: Picture` | M | switch |
| `UI97 brick 12: Platform profiles` | S | switch |
| `UI97 brick 13: scene slot and Picture in the roster` | S | switch |
| `UI97 brick 14: mosaic-emit-native, base` | M | switch |
| `UI97 brick 15: mosaic-emit-native, widened` | M | switch |
| `UI97 brick 16: Checker: contrast and large text` | M | switch |
| `UI97 brick 17: Text atoms` | S | switch |
| `UI97 brick 18: Button` | S | switch |
| `UI97 brick 19: Field and Input` | S | switch |
| `UI97 brick 20: Alert as a status line` | S | switch |
| `UI97 brick 21: RecordList` | S | switch |
| `UI97 brick 22: Picture component` | S | switch |
| `UI97 brick 23: Surface` | M | switch |
| `UI97 brick 24: Inject the text measurer` | M | switch |
| `UI97 brick 25: code39 to the bar` | M | publish |
| `UI97 brick 26: Parity corpus` | S | switch |
| `UI97 brick 27: A Serde-free core seam` | M | switch |
| `UI97 brick 28: code39-mosaic-app` | M | switch |
| `UI97 brick 29: MosaicBook shows screens` | S | switch |
| `UI97 brick 30: The screen` | S | switch |
| `UI97 brick 31: Screen vectors` | S | switch |
| `UI97 brick 32: TypeScript kit contract` | M | switch |
| `UI97 brick 33: Kit over DomPort` | M | switch |
| `UI97 brick 34: Picture as HTML boxes` | M | switch |
| `UI97 brick 35: mosaic-emit-web` | M | switch |
| `UI97 brick 36: The scene on the wire` | S | switch |
| `UI97 brick 37: JavaScript without npm` | M | switch |
| `UI97 brick 38: Browser adapter` | M | switch |
| `UI97 brick 39: Static web shell` | M | switch |
| `UI97 brick 40: Browser lane` | M | switch |
| `UI97 brick 41: PF02 acceptance` | S | switch |
| `UI97 brick 42: The switch` | S | switch |
| `UI97 brick 43: Publish-gate files` | M | publish |
| `UI97 brick 44: Stage 1 report` | S | after |
| `UI97 brick 45: Engine inventory` | S | stage 2 |
| `UI97 brick 46: Layout crates toward the bar` | M | stage 2 |
| `UI97 brick 47: Engine: tree and layout` | M | stage 2 |
| `UI97 brick 48: Engine: scene and software pixels` | M | stage 2 |
| `UI97 brick 49: Engine: text` | M | stage 2 |
| `UI97 brick 50: Engine: input and focus` | M | stage 2 |
| `UI97 brick 51: Metal drawing` | M | stage 2 |
| `UI97 brick 52: The window` | M | stage 2 |
| `UI97 brick 53: NSAccessibility provider` | M | stage 2 |
| `UI97 brick 54: VoiceOver and the agent in the window` | S | stage 2 |
| `UI97 brick 55: Stage 2 report` | S | stage 2 |

### 11.2 Gaps

A gap that a brick closes names the brick. A gap with no brick is work this
spec does not schedule.

| Issue title | Closed by |
|---|---|
| `Mosaic: a scene slot type and a Picture kernel primitive for app-supplied drawings` | bricks 11, 13 |
| `Mosaic: record slot type (list of named, typed fields)` | not scheduled |
| `Mosaic: Picture and Image require a text alternative at compile time` | bricks 11, 13 |
| `Mosaic: Status and Alert primitives with live-region semantics` | brick 9 |
| `Mosaic: HostInput declares a maximum length that every backend enforces` | brick 7 |
| `mosaic-text-ingest: one bounded, tagged path for run-time text values` | brick 6 |
| `mosaic-agent: bounded text argument for SetValue, under a grant` | brick 8 |
| `paint-instructions: a scene budget (node count, finite coordinates, total area)` | brick 11 |
| `barcode-layout-1d: take the font resolver as a parameter; drop text-native` | brick 24 |
| `mosaic-app-runtime: a Serde-free core seam over bounded-json` | brick 27 |
| `DomPort: a reviewed SVG subset for app-supplied drawings (security design)` | not scheduled |
| `MosaicBook: a Kernel section rendered from the recording kit, one entry per Kit primitive` | brick 3 |
| `mosaic-platform-profiles: windows-desktop, mac-desktop and qt-desktop` | brick 12 |
| `Mosaic web: a static shell with no bundler and no npm install` | brick 39 |
| `TypeScript packages: a browser build that needs no npm compiler` | not scheduled (brick 37 commits the output instead) |
| `Browser tests: one pinned, test-only runner shared by every package` | not scheduled (brick 40 reuses one) |
| `mosaic-compile: do not link Cairo unless the paint backend is asked for` | not scheduled |
| `UI95: where kernel primitive contracts live` | brick 4 proposes a path |
| `web-app-scaffold-generator: retire the electron-wrapper template` | brick 2 |
