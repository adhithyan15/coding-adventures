# journal-mosaic-app — Journal on the standard Mosaic application ABI (J3c-1)

Issue: [#14416](https://github.com/adhithyan15/coding-adventures/issues/14416) (J3c) ·
Engine: [`journal-core.md`](journal-core.md) · ABI: [`UI38-mosaic-native-application-runtime.md`](UI38-mosaic-native-application-runtime.md)

## What it is

The Rust application behind the Mosaic `journal-app` package (J3c-2). It puts
`journal-core` behind the standard `MosaicApp` trait (`mosaic-app-runtime`),
exactly as `task-mosaic-app` does for Trestle and `engram-mosaic-app` for Engram:
it turns engine state into the package's slot values (props) and the package's
events into engine commands. Every generated native host loads it as
`libmosaic_app` through `mosaic_app_capi::export_mosaic_app!`.

J3c is split so each half is reviewable: this crate (J3c-1) has no dependency on
the UI packages; the `journal-app` package (J3c-2) composes `mosaic-pkg-card`'s
`Card` (the timeline), the toolkit's `RecordList` (On this day) and
`DraftEditor` over these props.

## The editor model

The screen is a timeline beside one editor. The editor always holds a **draft**
for a **target**:

| target | draft | Save | Delete |
| --- | --- | --- | --- |
| `New` | empty until typed | creates an entry dated **today** and makes it the target | not offered |
| `Entry(id)` | that entry's title/body, as edited | writes the edits | deletes it; target → `New` |

- **Select** a timeline row → target that entry, draft loaded from it.
- **New entry** → target `New`, empty draft.
- **Cancel** → discard edits: draft reloaded from the target (empty for `New`).
- Typing only changes the draft; nothing reaches the engine until Save. This is
  the controlled-editor contract `DraftEditor` specifies.
- Saving an entirely empty new draft is a no-op with an announcement, not an
  empty entry.

## Props (the slot contract)

| slot | type | value |
| --- | --- | --- |
| `timeline-rows` | `list<list<text>>` | rows `[key, heading, title, subtitle, meta, badge, open-label]`, newest day first, drawn as Cards (see *Timeline rows on Card*) |
| `selected-key` | `text` | the target entry's id, `""` for `New` |
| `timeline-empty` | `bool` | no entries yet (drives the empty state) |
| `draft-title` | `text` | |
| `draft-body` | `text` | |
| `delete-label` | `text` | `"Delete"` for an existing entry, `""` for `New` (so `DraftEditor` hides the button) |

Row fields:

- `heading` — the day, e.g. `Thursday, 24 September 2026`, set **only on the
  first row of each day** (a flattened grouping, the shape `RecordList` also
  reads).
- `title` — the entry's title; for an untitled entry, the opening words of its
  body; failing that, `Untitled entry`. Never empty: it is the Card's title and
  the entry's part of the Open button's name, and an empty one would leave an
  unnamed row.
- `subtitle` — the first line of the body (markdown `#` markers stripped), at
  most 100 characters, cut on character boundaries; `""` when the title already
  came from the body.
- `meta` — `""` for now: no time of day yet (see *Time zones*).
- `badge` — `★` for a starred entry.
- `open-label` — `Open {title}`, the timeline Open button's accessible name.
  The layout cannot join strings, so the crate sends the whole name. Every row
  list carries it, `on-this-day-rows` and search hits included; `RecordList`
  reads only `row[0]`–`row[5]` and ignores it.

## Events

The wire name is the raw emit name (`onX`), as every generated host sends it.

| event | payload |
| --- | --- |
| `onSelectEntry` | `{ index }` — a row of the `timeline-rows` just rendered |
| `onNewEntry` | — |
| `onTitleChange` | `{ value }` |
| `onBodyChange` | `{ value }` |
| `onSaveEntry` | — |
| `onDeleteEntry` | — |
| `onCancelEdit` | — |

An unknown event is an error naming it (UI38 §4.1), and any error leaves the app
exactly as it was, so the host can retry. Only the editor fields are saved for
rollback: every journal change goes through `journal_core::apply`, which is
already all-or-nothing, so the journal itself is never cloned per keystroke.

**Drafts are capped at the engine's own limits** (title 512 characters, body
1 MiB). A draft over the limit is refused as it is typed, not accepted and then
unsaveable, so it can never grow the state file without bound.

## Ids and time

- Entry ids are minted here, `entry-{n}`, skipping any already in use — the
  core never mints (it validates: ≤ 64 printable ASCII bytes). The counter
  uses checked arithmetic and fails rather than repeats, and `restore` refuses
  a counter above 2^53 (a tampered one at `u64::MAX` used to spin forever).
- The clock is a plain `fn() -> u64` (milliseconds since the epoch), defaulting
  to the system clock and replaced in tests.
- **Time zones.** "Today" is the user's **local** date. The host passes its UTC
  offset in `StartContext.utc_offset_minutes` (UI38 "Local time"), so an entry
  written at 20:00 in New York is filed under that evening's date, not
  tomorrow's in UTC. A host that passes no offset gets the UTC date, which was
  the behaviour before. The offset is host context, not journal state, so it is
  not in the snapshot. It is applied before the last-writable clamp, so no
  offset can date an entry past 9999-12-31. The row `meta` still shows no time
  of day, because times need the entry's own offset stored (J4).

## Persistence

`snapshot()` serialises the journal, the target and the draft (schema
`journal-mosaic-app/state`, version 1), so an unsaved draft survives a restart.
`restore` refuses a foreign schema, another version, corrupt bytes, a journal
that fails `JournalState::validate()`, an oversized draft, or an implausible id
counter; a target naming a missing entry is
repaired to `New`.

## The package (J3c-2)

`code/programs/mosaic/journal-app` exports `JournalApp`. Its `.mil` declares
exactly the slots and events above. Its layout is a `HostNavigationSplit`:

- the **pane** holds a *New entry* button (`onNewEntry`), then `EmptyState`
  when `timeline-empty` is true, else a `For` over `timeline-rows` that draws
  each entry as a `Card` with an *Open* button (`selected` against
  `selected-key`, `onClick` forwarded as `onSelectEntry`); see *Timeline rows
  on Card* below;
- the **detail** holds `DraftEditor`, with the draft slots and `delete-label`
  bound and its change, save, delete and cancel events forwarded.

The pane's content sits inside a `HostScroll`; see *The pane scrolls* below.

The package's tests enforce the contract from both sides:

- the app's start props are exactly the slots;
- every declared emit is routed, and an undeclared one is rejected.

## The pane scrolls (JO-5)

A native window scrolls nothing unless the layout says so. The web never
showed the gap, because a browser page scrolls by default. Before this, the
pane had no scroll container on any native backend. In the declared
1100×760 window its controls end about 500px down (measured on a Compose
render), which leaves room for about two timeline rows. Every entry past
those was unreachable except through search: there was no scrollbar, no
keyboard scroll and no gesture. TaskApp had the same bug and fixed it the
same way (#14734).

**Layout.** The pane's `Column [ timeline ]` is wrapped, from outside, in a
vertical `HostScroll [ timeline-scroll ]`. Its padding therefore stays
inside the scroll, and the last row keeps its spacing at the end. The pane's
fixed 300px width, and everything inside the column, are unchanged. The
detail (the editor) is not wrapped: its content is bounded.

| Backend | The pane's scroll container |
| --- | --- |
| React, HTML, WebComponent | `<div style="overflow-y: auto; overflow-x: hidden">` (the page still scrolls as before) |
| SwiftUI | `ScrollView` inside the `NavigationSplitView` sidebar |
| Compose | `Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()))` |
| Flutter | `SingleChildScrollView`, in both the drawer and the side panel |
| Qt | `ScrollView`, horizontal bar off |
| XAML | `ScrollViewer`, vertical bar `Auto`, horizontal `Disabled` |

**Tests.**

- `package_compiles` requires that the split's pane is
  `HostScroll [ timeline-scroll ]`, with no axis (vertical), wrapping exactly
  `Column [ timeline ]`.
- `native_complete_gate` builds each native backend and requires the
  container above in the emitted source. A change that drops the scroll on
  one backend then fails here, not in a window.
- **Reachability on Compose desktop** (`conformance/compose/JournalScrollUiTest.kt`,
  run by CI's Compose lane with its own state file):
  - it writes enough entries to overflow the 1100×760 window;
  - it requires that the bottom-most row is **not** displayed, so the test
    really crosses the fold;
  - it scrolls the pane with the `ScrollBy` semantics action until that row
    is displayed;
  - it opens the row, and requires that the editor holds it.

  `performScrollTo()` is not used, because it hangs against the emitted
  scroll container (EM-11). The Android test already reaches rows through
  semantics. The iPadOS test's taps scroll on their own. Neither needs a
  change.
- **Rows below the fold in `JournalUiTest`.** Since the timeline became Card
  rows (about 220px each), the two-entry flow no longer fits the window: the
  second entry starts below the fold. Before it asserts a row or the empty
  state, the test scrolls the pane back to its top and then down with
  `ScrollBy`, a bounded number of steps, until that node is displayed. It
  still asserts *displayed*, never only *exists*.
- **Reachability on Flutter** (`conformance/flutter/journal_scroll_test.dart`):
  - it writes the entries through the runtime;
  - it requires that the bottom row starts below the window;
  - it drags the pane's `Scrollable` until the row is inside the window;
  - it taps the row, and requires that the editor holds it.

  Journal has no Flutter desktop lane in CI yet (Mosaic backlog item 13), so
  the file says how to run it, and that lane should adopt it.

## Timeline rows on Card (Mosaic backlog item 4)

The timeline's rows are drawn by `mosaic-pkg-card`'s `Card`, which gives
`Card` its first real consumer (product program §5). The probes, the design
and seven misfits are recorded in
[`journal-component-demand-audit-v1.md`](journal-component-demand-audit-v1.md),
"Card as the timeline row".

- **The package** depends on `mosaic-pkg-card = "0.2.0"`, and the timeline is
  a `For` over `timeline-rows` (search hits included, since they share the
  slot). Each row is:
  - the day heading (`row[1]`, a `Text` with the heading role);
  - a `Card` (`title` ← `row[2]`, `body-text` ← `row[3]`, `footer` ←
    `row[4]`);
  - an *Open* button (`a11y-label` ← `row[6]`, `selected` when
    `row[0] == selected-key`, `onClick` → `onSelectEntry`), with `row[5]`
    (the `★`) beside it.

  The open entry's row gets `-selected` parts. The button sits beside the
  card, not around it, because a `HostButton`'s children are dropped on six
  of eight backends (misfit M1, EM-8). "On this day" stays a `RecordList`.
- **This crate** appends a seventh row field, `open-label` = `Open {title}`,
  to every row list, because a layout expression cannot join strings.
  `RecordList` ignores it.
- **Card's style drops** (misfit M2) are pinned in `native_complete_gate`'s
  `CARD_STYLE_DROPS`, matched only on Card's own parts. The package stays
  native-complete with zero capability degradations.
- **Row height (misfit M7).** In the declared 1100×760 window a Card row plus
  its Open button is about 1.8× as tall as a `RecordList` row (measured on
  Compose: about 220px against 124px), so the second entry starts below the
  fold. This blocked adoption until the pane could scroll. It was resolved
  by:
  1. *The pane scrolls* (JO-5, above): every native backend now scrolls the
     pane, so every entry is reachable;
  2. the native UI tests scrolling to a row before requiring it to be
     displayed. Compose's `JournalUiTest` scrolls with `ScrollBy`, as
     `JournalScrollUiTest` does (`performScrollTo()` hangs, EM-11). The
     Android test reaches rows through semantics, and the iPadOS test's
     taps scroll on their own.

  The density is not won back. EM-8, which would let the card itself be the
  button and retire the Open line, or a compact Card variant would.
- **Tests find a row** by its button's part tag prefix, `timeline-entry-open`
  (`-selected` for the open entry), and its accessible name `Open {title}`:
  the Compose `contentDescription`, the Flutter `Semantics` label, the
  XCUITest `label`, the web `aria-label`. The visible text is "Open" on every
  row.

## Native hosts (J5a)

The first native host is **Qt on Linux**, in CI's "Round-trip Rust engine
through standard Qt binding" step, the same lane that launches TaskApp. It:

1. builds `journal-mosaic-app` as a cdylib (`export_mosaic_app!`);
2. emits `journal-app` with `--profile native-complete --runtime-library`, and
   requires no replaced generated files and zero degradations;
3. builds and installs the project, and checks that the installed
   `libmosaic_app.so` is the one built;
4. launches the installed `JournalApp` offscreen twice against one state file.
   Each launch must stay up for five seconds, with the runtime present and no
   missing prop or QML error; the second exercises restore;
5. runs the package's own `cargo test`.

The lane is triggered by `journal-core`, `journal-mosaic-app` and the
`journal-app` package (`mosaic_qt_runtime_ci_acceptance.py`).

**SwiftUI and Compose (J5b)** emit with the same strict binding, pin the same
empty reports, and then build: `swift build` on macOS and `gradle
compileKotlin` on Linux. The same three packages trigger their lanes. Neither
launches Journal yet; for both, a launch needs a harness like TaskApp's.
Flutter and XAML follow. The web host waits on a wasm clock:
`SystemTime::now()` panics on `wasm32-unknown-unknown`.

## The browser (J5c)

The same crate is the browser runtime. It is built for `wasm32-unknown-unknown`
and exported through `mosaic_app_wasm::export_mosaic_wasm!`, the standard
lifecycle bridge VisiCalc uses: `create`, `dispatch`, `snapshot`, `restore`
and `destroy` over `mosaic_wasm_call`. The native C ABI is unchanged.

**The clock is the host's.** `std::time::SystemTime::now()` panics on
`wasm32-unknown-unknown`, which has no clock of its own. On wasm32 the clock is
a module import, `journal.now_ms() -> f64` (milliseconds since the epoch).
The browser host passes `Date.now` through a shim that must **return**. An
exception thrown out of an import would unwind past Rust frames, so the shim
catches everything and returns NaN:

```js
{ journal: { now_ms: () => { try { return Number(Date.now()); } catch { return NaN; } } } }
```

A value that is not finite, is negative, or is later than 9999-12-31 reads as
0 (the epoch), never as a panic or a wrapped date. The upper bound matters:
journal-core writes four-digit years and reads back only 0–9999, so an entry
dated later would make the *whole* snapshot refuse to restore. The same bound
applies to the native `SystemTime` reading. The module needs the import to
instantiate.

**Event names, bare or prefixed.** Native hosts send the raw emit name
(`onSelectEntry`). The generated React component dispatches `type:
"selectEntry"`. Journal accepts both: a bare name whose first letter is
lower-case is read as `on` plus that name capitalised. This is the same
normalisation task-, VisiCalc- and SPICE-mosaic-app apply in the other
direction. An unknown event is still an error that names what was sent.

J5c-1 is this runtime and a Node test that drives it through the real
`mosaic-host.mjs` loader. The React web host that mounts `JournalApp` over it
is J5c-2.

### The web host (J5c-2)

`code/programs/mosaic/journal-app/host/web` is a Vite and React page that
mounts the generated `JournalApp` over this runtime, in the same shape as
VisiCalc's host.

- **Build:** `scripts/build-web.sh` compiles `journal-app` with the React
  backend for both themes (into `src/components/{light,dark}`, git-ignored). It
  also builds the wasm32 runtime and copies it into `public/`.
- **Boot:** the page fetches the wasm, loads it through `mosaic-host.mjs` with
  the guarded clock shim, and creates the app with the preferred colour
  scheme and the browser's UTC offset (`utcOffsetMinutes`). An implausible
  offset is left out, and the app falls back to UTC.
- **Rendering:** props are passed through with kebab-case keys turned into
  camelCase, and the component's `dispatch({type, ...payload})` goes straight
  to `host.dispatch`. The host translates nothing and owns no state. The
  runtime's announcements go to a polite live region, and a refused event's
  message to an alert.
- **Persistence:** after each dispatch the host takes `snapshot()` and stores
  it in `localStorage` under `journal-mosaic/state`. It stores the snapshot's
  bytes as text, because they are the runtime's JSON. On boot, a stored
  snapshot is restored. If the runtime refuses it, the stored value is **kept**
  under a key of its own, `journal-mosaic/state.unreadable.<time>`. It is never
  deleted, and a later refusal never overwrites an earlier one. The journal
  then starts empty, and an alert says so. If saving fails (quota, private
  mode), an alert says so and the journal keeps working in memory.
- **One writer.** When another tab changes the stored journal (a `storage`
  event), this tab stops saving and asks for a reload. Its snapshot is older,
  and writing it would silently undo the other tab's work.
- **Tests (Vitest and jsdom):** they use the real wasm to check four things:
  - the empty state renders;
  - writing and saving an entry puts it on the timeline;
  - a reload restores it;
  - an unreadable stored value is kept aside rather than lost.
- **CI:** `.github/workflows/journal-mosaic-web.yml`, modelled on
  `visicalc.yml`, runs the tests and the production build. The old TypeScript
  Journal and its `deploy-journal.yml` are untouched; retiring them is J5
  release work.

### Published at /journal/ (J5d)

The owner decided (2026-09-25) that this app **replaces** the old TypeScript
Journal on the web.

**What was there.** `deploy-journal.yml` built the old app and published it with
`actions/deploy-pages`, as a Pages *artifact*. The site is not built from
artifacts; it is built from the `gh-pages` branch, where every other app is
published into its own directory. So `/journal/` was never served: it returns
404, although every run reported success. The artifact deployment also names
the whole site as its target, which is the wrong mechanism for one
subdirectory.

**What replaces it.** `deploy-journal.yml` now publishes this app the way
`deploy-task-app.yml` publishes Trestle:

- on a push to `main` touching the Mosaic Journal, its runtime or its
  toolchain;
- the web host built with a **release** wasm (`JOURNAL_WASM_PROFILE=release`;
  the default stays debug for local development and tests);
- the bundle checked by `verify_relocatable_bundle.py` from a subdirectory;
- the wasm checked to be in the bundle and fetched by a **relative** URL;
- pushed by `code/scripts/deploy_gh_pages.py` into `gh-pages` under `journal/`,
  keeping the files already there so sibling sites stay.

Two changes make the bundle relocatable, as #13832 did for Trestle: Vite's
`base` is `"./"`, and the page fetches `journal_mosaic_app.wasm` relative to the
document instead of from `/`.

**Data.** The old app kept its entries under its own storage keys, and this app
uses `journal-mosaic/state`, so neither can overwrite the other. Importing the
old app's entries stays deferred. The old app's code is unchanged. Its
Electron release is retired: `release-journal.yml` now releases this app
(J5e, below).

## Release (J5e)

`.github/workflows/release-journal.yml` publishes the Mosaic Journal as one
GitHub Release per version. It follows `release-task-app.yml` and
`release-engram.yml`. `code/scripts/journal_release.py` holds every check
and archive step, and `code/scripts/tests/test_journal_release.py` tests it.

### What it replaces

The workflow used to build the **old** TypeScript Electron app
(`code/programs/typescript/journal-app`) and attach its installers whenever a
`journal-v*` tag was pushed. It never ran: no `journal-v*` tag exists, and
there are no Journal releases. Pushing such a tag would have published the
old app, which the owner has already replaced on the web (J5d). The tag-push
trigger is therefore removed, together with the Electron build.

The old program stays in the tree, unchanged and still buildable. Nothing
releases it any more. Deleting it is a separate decision (#14416: the Electron
shell is retired once its replacement ships).

### Identity

- **Tag:** `journal-v<semver>`, for example `journal-v0.1.0`, in the same shape
  as `task-app-v*` and `engram-v*`.
  - The version is strict SemVer (semver.org's reference expression), so
    `0.1`, `01.0.0` and `1.2.3.4` are refused.
  - The tag must be exactly `journal-v` followed by the version.
  - A version with a prerelease part (`0.1.0-rc.1`) publishes as a
    prerelease.
- **Commit:** the full 40-hex SHA the dispatch ran on. Every build job checks
  out that commit, and the release tag is created at it.
- **Package version:** `[package] version` in `mosaic-package.toml` must
  equal the release version. A release cannot publish a package that names
  itself differently.

### Triggers

| Trigger | What runs | Publishes? |
| --- | --- | --- |
| `workflow_dispatch` with `version` and `tag` inputs, from `main` | every job | yes, once |
| `pull_request` to `main` touching the release lane's inputs | every job, as `0.0.0-ci` / `journal-v0.0.0-ci` | no |

There is no tag-push trigger, the same choice the two sibling workflows made.
A pushed tag publishes whatever commit it points at. A dispatch names the
version and tag first, so they are checked against each other, the changelog
and the manifest before anything is built. The workflow then creates the tag
itself, at the validated commit. It does so atomically, through the refs API,
which refuses a tag that already exists, and it reads the tag back before
running `gh release create --verify-tag`. A tag pushed in the gap after the
last availability check therefore fails the run rather than being adopted.
(For a tag that already exists, `--target` would be silently ignored.)

A dispatch is refused if:

- it did not run from `refs/heads/main`;
- the tag already exists;
- a release with that tag already exists (checked again just before
  publishing, because the builds take a while);
- either of those lookups fails. A failed lookup is not read as "absent".

The pull-request run is path-filtered to the lane's own inputs. These are the
workflow, the helper and its test, the shared archiver and bundle checker it
reuses, the Journal package, its Rust runtime and core, and the Mosaic
toolchain the payloads are built from. A change that would break a release is
therefore caught by the pull request that makes it, not at dispatch time.

### Changelog

The package's changelog is sharded (`CHANGELOG.d/`, bullet entries under the
single section heading in `_meta.md`). `journal_release.py validate-changelog`
checks it:

- **Always:**
  - `_meta.md` has exactly one `## ` section heading, either
    `## <semver> — unreleased` or `## <semver> — YYYY-MM-DD` (a real date);
  - that version equals the manifest version;
  - there is at least one shard;
  - every shard is named `NNNNN-SLUG-xxxxxxxx.md` and starts with a top-level
    `- ` bullet.
- **When publishing:** the heading must be `## <version> — YYYY-MM-DD`, for the
  version being released. So the release PR dates the section, and a release
  cannot ship notes that still say "unreleased".

The release notes are the section's entries in document order, newest first,
followed by a fixed "What is in this release" block (below).

### Payloads

The first release ships only what CI already **runs**, not what it merely
compiles. A payload that is never launched can pass every check and still
open to a blank window.

| Payload | Built from | Verified in the release lane |
| --- | --- | --- |
| `journal-web-v<V>.zip` | `host/web` with `JOURNAL_WASM_PROFILE=release` | `cargo test -p journal-mosaic-app`; the host's Vitest suite against the real wasm; `npm run build`; the shipped wasm is byte-identical to the one just built; `verify_relocatable_bundle.py` serves it from a subdirectory; the wasm is fetched page-relative |
| `journal-qt-linux-v<V>.zip` | `mosaic-compile --backend qt --profile native-complete`, then `cmake --install` | the native-complete report is clean; the installed `libmosaic_app.so` is the release runtime; the **extracted archive** launches offscreen twice against one state file (the second launch restores), then quarantines an unreadable state file byte-for-byte as `.corrupt` |
| `journal-compose-linux-v<V>.zip` | `mosaic-compile --backend compose --profile native-complete`, then `gradle createDistributable` | the same report and runtime checks; the extracted app image launches under Xvfb twice, then the same quarantine check |

The Linux payloads are portable unpack-and-run trees, not distribution
packages:

- Qt needs Qt 6.8 libraries on the machine.
- The Compose app image bundles its own JVM.
- Each one carries an `INSTALL.txt`. It says how to run the app, that it is
  unsigned, and that `MOSAIC_APP_STATE_PATH` chooses where the state file
  lives.

Every archive has one top-level directory named after the file. It contains
a `SOURCE_COMMIT` file and is written by `engram_release.py`'s hardened
archiver, not by a copy of it. That archiver sorts members, stores symlinks
as links, keeps file modes, and refuses unsafe names, hard links and
case-colliding paths. A `SHA256SUMS` file covers the payloads. The publish job
requires the downloaded set to be **exactly** `artifact-names` plus
`SHA256SUMS`, so a build job that silently produced nothing cannot shrink a
release.

The smoke launches always set `MOSAIC_APP_STATE_PATH` to a scratch file, so a
lane can never read or write a real journal.

**Not in the first release, and why:**

- **SwiftUI (macOS):** CI runs `swift build` (debug) on the emitted package and
  never launches it. There is also no `.app` bundling for Journal yet: no
  Info.plist identity and no icon. TaskApp has both (`archive-macos-app`), but
  they are Trestle-specific.
- **Flutter desktop:** CI has no Journal desktop lane. Flutter runs Journal only
  on the Android emulator and the iOS simulator.
- **XAML (Windows):** CI has no Journal lane.
- **Qt and Compose on macOS and Windows:** CI runs Journal on these toolkits on
  Linux only.
- **Mobile (Android, iOS, iPadOS):** CI builds and UI-tests Journal there, but
  distributing a mobile app needs signing and a store or sideload decision.
  This release does not make that decision.

Each of these joins the release when a CI lane launches it, as the Linux lanes
do now.

### Out of scope

- **Signing and notarization.** Nothing is signed. This is the same open
  decision as Trestle's (TR-6, #13977).
- **Mobile distribution**, as above.
- **An upgrade fixture.** TaskApp's release restores a committed v0.1.0 state
  from the stable state path. Journal has no previous release to upgrade from,
  so its first release only checks that a launch restores the state the
  previous launch left. The shared release-state gate in #18311
  (`mosaic_release_state_gate.py`) is not on `main` yet, so this lane does not
  depend on it. Adding a committed Journal fixture through that gate is the
  follow-up, and it is needed before the second release.
- **Attestation.** Neither sibling workflow attests its payloads. This lane
  matches them: provenance is `SOURCE_COMMIT` plus `SHA256SUMS`.
- **Installers** (`.deb`, `.dmg`, `.msi`).

### Permissions

- The workflow defaults to `contents: read`.
- Only the publish job has `contents: write`, and it runs only on
  `workflow_dispatch`.
- No job gets `id-token` or `attestations`, and none uses an environment.
- Every action is pinned to a full commit SHA, with its version in a trailing
  comment.
- Every checkout sets `persist-credentials: false`. The publish job passes its
  token to `gh` through `GH_TOKEN` only, never through `.git/config`.
- No `run:` block contains a `${{ }}` expression. Values reach the shell
  through `env:`.

`test_journal_release.py` checks each of these properties on the workflow
file, and the validate job runs that test.

## Search (J4a)

A search field above the timeline turns it into search results. The engine
already does the searching (`journal_core::projections::search`: every term
must match, title and tag hits rank above body hits, then newest first, at most
16 terms from the first 1,024 characters, a snippet of at most 160 characters).
This adds the UI and nothing else.

**State.** `search_query: String`. It is **not** in the snapshot: search is a
way of looking at the journal, not part of it, so a restart opens the full
timeline. A query longer than the engine reads (1,024 characters) is refused
as it is typed, like an oversized draft, so it cannot grow the update echoed on
every keystroke.

**Slots** (added to the table above):

| slot | type | value |
| --- | --- | --- |
| `search-query` | `text` | the field's value |
| `searching` | `bool` | the query has a non-blank character |
| `no-matches` | `bool` | `searching` and no entry matches |

While `searching`, `timeline-rows` holds the hits in rank order instead of the
day groups:

- `heading` is `""`, because results are ranked, not grouped by day;
- `title` and `badge` are as for a timeline row;
- `subtitle` is the engine's snippet around the first body match;
- `meta` is the entry's day in short form (`24 Sep 2026`), so a hit still says
  when it was written. It is short because `meta` shares a line with the
  title button in the 300px pane: rendered on Compose, the long heading form
  ("Thursday, 24 September 2026") did not fit beside a title and was drawn
  over it. *Changed from the first draft, which reused the heading form.*

`timeline-empty` stays "the journal has no entries". A search that matches
nothing is `no-matches`, not `timeline-empty`, so the two empty states can say
different things.

**Events** (added to the table above):

| event | payload |
| --- | --- |
| `onSearchChange` | `{ value }` |
| `onClearSearch` | — |

`onSelectEntry`'s `index` is a row of whatever `timeline-rows` was last
rendered: a result while searching, a timeline row otherwise. Selecting,
saving and deleting do not clear the query. The results are recomputed, so an
entry edited so that it no longer matches drops out.

**Layout.** In the pane, under *New entry*:
- a `Row [ search-bar ]` holds a `HostInput [ search-input ]` (placeholder
  "Search", accessible name "Search entries") and, only while `searching`, a
  *Clear* button;
- then `EmptyState` "No entries yet" when `timeline-empty`;
- else `EmptyState` "No entries match" when `no-matches` (a second
  `EmptyState` mount, #15959);
- else the timeline's Card rows, one per hit.

## Stars (J4b)

The engine stores `Entry::starred` (`Command::SetStarred`) and filters on it
(`EntryFilter::starred_only`). Rows already show a starred entry's `★` badge.
This adds the two controls.

**State.** `starred_only: bool`. Like the search query, it is a way of looking
at the journal, so it is **not** in the snapshot.

**Slots:**

| slot | type | value |
| --- | --- | --- |
| `star-label` | `text` | `"Star"` or `"Unstar"` for an existing entry, `""` for `New` (so the button is hidden) |
| `starred-only` | `bool` | the filter is on (the filter button shows as selected) |
| `no-starred` | `bool` | `starred-only`, not searching, and no entry is starred |

`starred-only` applies to the timeline **and** to search results: both use
`EntryFilter { starred_only, .. }`. A search that finds nothing is still
`no-matches`, whether the filter is on or off. `no-starred` covers only the
plain timeline, so each empty state says the right thing.

**Events:**

| event | payload |
| --- | --- |
| `onToggleStar` | — stars or unstars the entry in the editor; an error for `New` |
| `onToggleStarredFilter` | — |

Toggling a star changes only `starred`. The draft is not saved with it, so an
unsaved title edit stays unsaved (Cancel still reverts it). With the filter on,
unstarring the open entry drops it from the list but keeps it in the editor.

**Layout.**
- **Pane:** under the search bar, a *Starred only* toggle button (`selected`
  bound to `starred-only`, UI86). Then the list's empty states, in order:
  - "No entries yet";
  - "No entries match";
  - a third `EmptyState`, "No starred entries", when `no-starred`.
- **Editor:** above `DraftEditor`, the *Star* / *Unstar* button when
  `star-label` is set.

## On this day (J4c)

Day One's best-loved screen: what you wrote on this date in earlier years. The
engine already answers it (`journal_core::projections::on_this_day`: entries
on today's month and day in earlier years, most recent year first, with a
29 February entry recalled on 28 February in a non-leap year). This shows the
answer above the timeline.

**Today** is the user's local day, as for filing entries (`today(clock, UTC
offset)`), so the recall follows the user's clock, not UTC's.

**Slots:**

| slot | type | value |
| --- | --- | --- |
| `on-this-day-rows` | `list<list<text>>` | `RecordList` rows for the recalled entries |
| `has-on-this-day` | `bool` | there are recalled entries and no search is running |

Rows use the timeline row shape. `heading` is set on the first row of each
year, as `1 year ago · 24 Sep 2025` (or `N years ago · …`). `meta` is `""`
because the heading already says when. The *Starred only* filter applies here
too, since every projection shares one `EntryFilter`. During a search the
section is hidden and the results take the pane.

**Event:**

| event | payload |
| --- | --- |
| `onSelectOnThisDay` | `{ index }`, a row of the `on-this-day-rows` last rendered |

It opens the entry in the editor exactly as `onSelectEntry` does. It has its
own event because each list (the timeline and On this day) indexes its own
rows. The open entry is highlighted in both lists, since both bind
`selected-key`.

**Layout.** In the pane, above the timeline's empty states and list: when
`has-on-this-day` is set, an "On this day" heading and a `RecordList` mount.
Since the timeline became Card rows this is the layout's only `RecordList`
mount, so its parts keep their plain names. (While the timeline was a
`RecordList` too, this was the second mount and the resolver suffixed its
parts `-m2`, #15959.)

## Tags (J4d)

The engine stores an entry's tags (`Command::SetTags`, which tidies them and
drops case-insensitive duplicates), counts them (`tag_counts`) and filters on
one (`EntryFilter::tag`). J4d adds a way to write tags and a way to filter by
them.

**Writing.** The editor gains a *Tags* field. Tags are typed comma-separated
("travel, family") and belong to the **draft**, like the title and body:
- `draft_tags: String` is in the snapshot (`#[serde(default)]`, so older
  version-1 snapshots still load);
- selecting an entry loads its tags as `travel, family`, Cancel reverts them,
  and Save writes them;
- Save validates the tags with `normalize_tags` **before** writing anything, so
  a bad tag (too long, a control character, more than 64 tags) fails the whole
  Save and leaves the journal unchanged. Only then does it run
  `CreateEntry` / `EditEntry`, followed by `SetTags`.

The field is capped as it is typed at what 64 tags of 64 characters could
take, so it cannot grow the update without bound.

**Showing.** A timeline or On-this-day row's `meta` is its tags, as
`#travel #family`, at most 24 characters (cut with `…`). It is short for the
reason search `meta` is: `meta` shares a line with the title button in a 300px
pane. A search row's `meta` stays the day.

**Filtering.** When any entry has a tag, the pane shows the tags as a
`SegmentedControl` of options such as `#travel (3)`, most used first
(`tag_counts`). The options count every entry, not the filtered list, so they
never vanish under the filter they set. Selecting a tag filters the timeline,
search and On this day (`EntryFilter::tag`), and selecting it again clears the
filter. `tag_filter` is a view, like `starred_only`, so it is not persisted. A
selected tag that no longer exists (its last entry was deleted or retagged)
stops filtering.

**Slots:** `draft-tags` (`text`), `tag-options` (`list<text>`),
`selected-tag-index` (`number`, `-1` for none), `has-tags` (`bool`).

**Events:** `onTagsChange { value }`, `onSelectTag { index }`, where index is
an option of the `tag-options` last rendered.

## An entry's day, and draft errors (J4e)

An entry is filed under the day it was written. J4e lets the user move it
(a late entry about yesterday, or a back-dated diary). The engine already has
`Command::SetEntryDate` and `Date::parse_iso`, which reads years 0 to 9999
and real calendar days only.

**The draft gains a day.** An editor *Date* field (`YYYY-MM-DD`) belongs to
the draft, like the title, body and tags:
- `draft_date: String` is in the snapshot (`#[serde(default)]`);
- selecting an entry loads its day, New leaves it blank, and Cancel reverts it;
- a blank date means **today** (the user's local day, as before), so the
  common case needs no typing.

On Save the date is checked **before anything is written**, like the tags.
Then Save runs `CreateEntry` with that day, or `EditEntry` plus
`SetEntryDate` when the day changed, followed by `SetTags`. The field is
capped at 32 characters as it is typed.

**Draft errors are shown, not thrown.** Save now reports a bad date or a bad
tag the way Trestle reports a bad due date (#14013): the update succeeds, the
journal is unchanged, and a `draft-error` slot says what to fix:
- "Use a real date in YYYY-MM-DD format."
- "Tag 2 is too long (64 characters at most)."

J4d returned an error from `dispatch` instead. That was correct for the
journal, which stayed unchanged, but silent for the person typing. Any event
other than Save clears the message, and the next Save sets or clears it
again.

**Slots:** `draft-date` (`text`), `draft-error` (`text`, `""` when there is
nothing to fix).

**Event:** `onDateChange { value }`.

**Layout.** In the editor: a *Date* field beside the *Tags* field, and the
error text above `DraftEditor` when set.

## Journals (J4f)

Day One keeps several journals (Personal, Work, Travel). The engine already
does too: `CreateJournal` (names unique case-insensitively, at most
`MAX_JOURNALS`), and entries that each belong to one journal
(`EntryFilter::journal`). Until now Journal only ever used the built-in
"Personal".

**Switching.** The pane shows the journals as a `SegmentedControl` (a second
mount, after the tags): "All journals", then each journal by name in the
order it was created. Selecting a journal filters the timeline, search, On
this day and the tag counts (`EntryFilter::journal`). "All journals" clears
the filter. `journal_filter` is a view, like the other filters, so it is not
persisted. A selected journal that no longer exists stops filtering.

**Creating.** Under the switcher, a *New journal* field and an *Add journal*
button run `CreateJournal`:
- the id is minted as `journal-{n}`, skipping any already in use;
- the name is the field's text, trimmed;
- a blank name does nothing;
- a name the engine refuses (a duplicate, too long, or too many journals)
  is said in words in `journal-error`, like `draft-error`;
- on success the field clears and the new journal is selected.

**Filing.** A new entry is created in the selected journal, or in Personal
when "All journals" is selected. Moving an existing entry between journals
is later work.

**Slots:** `journal-options` (`list<text>`), `selected-journal-index`
(`number`, `0` for All journals), `new-journal-name` (`text`),
`journal-error` (`text`).

**Events:** `onSelectJournal { index }`, `onNewJournalNameChange { value }`,
`onAddJournal`.

## An entry's journal (J4g)

The editor says which journal the draft belongs to, and Save can move it.
The engine already has `MoveEntry`.

**The picker.** Above the Date field, when there is more than one journal,
the editor shows a *Journal* `SegmentedControl` (a third mount, after the
pane's two). It lists each journal by name, in the pane's order but without
"All journals", with the draft's journal selected. Choosing another option
changes only the draft; choosing the selected one again does nothing.

**The draft's journal.** `draft_journal` joins the draft (in the snapshot,
`#[serde(default)]`, so older snapshots still load):
- a new draft starts in the pane's selected journal, or Personal under "All
  journals" (this replaces J4f's rule, and says the same thing);
- opening an entry sets it to the entry's journal, and Cancel reloads it;
- Save files a new entry there, and runs `MoveEntry` for an existing entry
  whose journal changed. As with the date, the move is checked before
  anything is written, so a refused Save writes nothing;
- a draft whose journal no longer exists (a restored snapshot) falls back
  to the entry's own journal, or Personal for a new draft.

An entry moved out of the journal the pane is filtered to leaves the
timeline but stays open in the editor, like unstarring under *Starred only*.

**Slots:** `draft-journal-options` (`list<text>`), `draft-journal-index`
(`number`), `has-journals` (`bool`, more than one journal).

**Events:** `onDraftJournalChange { index }`.

## An empty journal (J4h)

A journal can be empty while others are not: a newly added one, or one
whose entries were moved away. Until now the pane then showed nothing below
the filters, as if the list had failed to load.

A fourth `EmptyState` mount says so instead: "No entries in this journal",
with "New entries you write while it is selected are filed here." It shows
when a journal is selected, that journal has no entries, and there is no
search (a search that finds nothing is `no-matches`, as before). The pane
picks one empty state, in this order:

1. `timeline-empty`: no entries in any journal ("No entries yet");
2. `no-matches`: searching, and nothing matches;
3. `journal-empty`: the selected journal has no entries;
4. `no-starred`: *Starred only*, and nothing starred;
5. otherwise the timeline.

`journal-empty` comes before `no-starred` because it is the more accurate
reason: with no entries there is nothing to star.

**Slots:** `journal-empty` (`bool`).

## Renaming and deleting a journal (J4i)

The engine has `RenameJournal` and `DeleteJournal { move_entries_to }`.
Under the *New journal* row, while a journal (not "All journals") is
selected, a row offers **Rename** and **Delete journal**.

**Rename** gives the selected journal the name in the *New journal* field,
trimmed, and clears the field. A blank name does nothing. A name the engine
refuses (a duplicate, too long, or several lines) is said in
`journal-error`, the same words as for Add. Personal can be renamed; its id
does not change.

**Delete journal** removes the selected journal and **moves its entries to
Personal**. It never deletes entries, so no confirmation is needed. The
pane then shows "All journals", and a draft filed in the deleted journal
falls back as J4g's `draft_journal()` already does. Personal itself cannot
be deleted: restoring a snapshot requires it, so the button is not offered
while Personal is selected.

**Slots:** `can-rename-journal` (`bool`: a journal is selected),
`can-delete-journal` (`bool`: a journal other than Personal is selected).

**Events:** `onRenameJournal`, `onDeleteJournal`.

## Export (J6a)

An **Export** button saves the whole journal to a file the person chooses,
through Mosaic's standard `files.save` effect (UI87 §7). The app writes no host
code: Compose answers it with its platform library, the browser with
`mosaic-file-effects.mjs`, and a backend without a platform library yet fails
the effect, which the app reports.

- **Event:** `onExportJournal`. The runtime emits one `Await` effect:

  ```text
  files.save {
    suggestedName: "journal-YYYY-MM-DD.json",    -- the user's today
    accept: ["application/json"],
    bytes: base64(<export file>)
  }
  ```

  While it is outstanding, a second Export does nothing, and the button is
  disabled (`exporting`).
- **The file** is Journal's own versioned JSON, so a later Import can load it
  with the same validating `restore` (UI47 §8.3):

  ```json
  { "format": "coding-adventures-journal",
    "schema": "journal-mosaic-app/state", "version": 1,
    "state": { ...the snapshot state... } }
  ```

  `state` is the whole snapshot state, so it includes the editor's unsaved
  draft (title, body, tags, date, journal) exactly as the browser already
  stores it; that is what lets Import restore the app as it was. The bytes
  are captured when Export is pressed (UI47 §8.3). Files larger
  than the 16 MiB `files.save` limit are refused before the effect, with a
  message.
- **Results.** `ok { name }` shows "Exported to NAME"; with `download: true`
  (the browser fallback) it shows "Downloaded NAME". `cancelled` shows
  nothing. `failed { message }` shows "Couldn't export: MESSAGE". The status
  line is `export-status`; it is not persisted.
- **Persistence while exporting.** A pending Await blocks snapshots (UI47
  §8.1), so hosts defer autosave until the export completes, including for
  edits made meanwhile; the answer's update saves everything at once. The
  journal is unchanged by an export either way. A host-supplied name or
  message loses control and bidirectional/zero-width format characters before
  it reaches the status line.

Markdown export (readable, one-way) and Import are later steps.

## Deferred

Release payloads beyond web, Qt Linux and Compose Linux: SwiftUI, Flutter desktop, XAML, the other desktop platforms, and mobile (J5e above says what each one waits on); a Journal upgrade fixture through the shared release-state gate (#18311); the markdown preview;
(search J4a, stars J4b, on-this-day J4c, tags J4d, an entry's day J4e and journals J4f an entry's journal J4g, an empty journal J4h and renaming and deleting a journal J4i are above; export J6a is above); import; Markdown export; importing the TypeScript app's entries; export on SwiftUI, Qt, XAML and Flutter, which arrives with their platform libraries (UI87 §7.3).
