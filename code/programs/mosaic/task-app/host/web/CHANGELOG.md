# Changelog

All notable changes to the `task-app-web` host are documented here.

## 2026-12-25 (Security: jsdom no longer runs markup scripts in tests)

- vitest defaults jsdom to `runScripts: "dangerously"`, which runs `on*`
  handlers and created `<script>` elements found in the test page. jsdom is not
  a sandbox. The vitest config now sets `"outside-only"`. Test-only; no
  dependency or lockfile change.
- `__tests__/webcomponent-host.test.ts` alone keeps `"dangerously"`, through a
  file pragma: the emitted TaskApp custom element wires its controls with inline
  `on*` attributes.

## [0.1.0] - Unreleased

### Security

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.

### Fixed — jsdom 31 clears GHSA-wp8c-jm64-5g84

The test dependency moves from jsdom `^25.0.0` to `^31.1.0`, so the lockfile
resolves `parse5` 8.1.1 instead of the vulnerable 7.3.0. Test-only; the shipped
bundle is unchanged.

### Changed — IndexedDB factory injected at the boundary

- `openWorkspaceStorage` in `src/persistence.ts` now passes `globalThis.indexedDB` as the second argument to
  `IndexedDBStorage`, which takes its IndexedDB factory by injection instead of
  reading the global (Vitest-exit wave 41). Behaviour is unchanged: when the
  factory is missing, `open()` still rejects and the app falls back to
  `MemoryStorage`.

### Fixed — every typed name is trimmed as task-mosaic-app trims it (6e2b)

Every place a typed name or label was trimmed with `.trim()` now uses
`trimWhiteSpace`, Unicode `White_Space`, which is Rust's `str::trim`:
`addTask` and the `newTaskNameChange` error clear, `saveTaskEdit` and the
`editTaskNameChange` error clear, the Sheet Name column's `renameTask` write,
each comma-separated part of the Sheet Labels column, `addLabel`,
`addProject` / `addSubproject`, `createChecklist` and the checklist item
composer. `.trim()` keeps U+0085 and strips U+FEFF, so the same typed name was
stored differently here and natively, and a lone U+0085 created a task here
that task-mosaic-app refuses (`task-app-data-model.md`, "Typed names are
trimmed of Unicode White_Space"). Dates, the Done, % Complete, Priority and
Status cells and the Sheet filter are not names and keep `.trim()`.
`__tests__/task-name-trimming.test.ts` checks `trimWhiteSpace` removes exactly
the 25 `White_Space` code points over the whole BMP, then runs every case of
TaskApp's new `fixtures/task-name-trimming-v1.json`, which the native adapter
runs too, through all eight composers.

### Added — task names are capped at 512 scalars, counted as natively (6e4)

Every field a task name is typed into now refuses an edit past
`TASK_NAME_MAX_CHARS` (512) as it is typed, through the note title's
`draftFits`: `newTaskNameChange`, `editTaskNameChange`, `noteTaskNameChange`,
and `sheetFormulaChange` / `sheetEditCommit` while the Sheet edits the Name
column (a refused commit leaves the edit open, as the native rollback does).
An over-cap value may still shrink, so a task named before the cap, which
loads whole, can be edited down. `saveTaskEdit` refuses a grown over-cap name
with `TASK_NAME_TOO_LONG` in `editTaskNameError`, and `addTask` does the same
in `newTaskNameError` for parity with the native adapter's restored draft
(drafts are not persisted here, so typing cannot reach it). `addTask` and
`saveTaskEdit` now also check the engine's result: task-core refuses an
over-cap name itself, and `addTask` used to go on to set a duration and link
a dependency for a task that was never created.

The unit is the Unicode scalar value, as Rust's `str::chars`: the new
exported `scalarCount` counts code points (a surrogate pair is one, a lone
surrogate one) in a code-unit loop that can stop one past a limit, and
`taskNameFits` uses it. `String.length` would count 😀 twice and refuse 512
emoji that the native host accepts. `CHECKLIST_TEXT_MAX` is now defined as
`TASK_NAME_MAX_CHARS`, which it always equalled. The new
`__tests__/task-name-limit.test.ts` runs every case of TaskApp's new
`fixtures/task-name-limit-v1.json` against the real engine, which the native
adapter runs too, plus the edit field, the Sheet cell, the attach field, the
engine's own refusal and a legacy over-cap task.

### Fixed — a note's task name matches as task-mosaic-app matches it (6e2)

The *Attach to task* name already matched with `toLowerCase()`, and
task-mosaic-app now matches with Rust's `to_lowercase()`, the same Unicode
default lowercasing (`task-app-notes-ui-v1.md`, addendum v1.4). Two smaller
differences between the hosts are closed here too. `tasksByName()` let the
last of two tasks whose names lowercase alike win; the first, in the
engine's ascending-id order, now wins, as natively. And the typed name was
trimmed with `.trim()`, which strips U+FEFF and keeps U+0085, unlike Rust's
`str::trim`; it is now trimmed of Unicode `White_Space` by the new exported
`trimWhiteSpace`. The new `taskNameKey` is the lowercasing, in one place.
`trimWhiteSpace` walks inward from each end instead of using a
`^\s+|\s+$`-style regex, which backtracks quadratically on a long run of
inner spaces (100,000 spaces froze Save for about 9.5 s); a test pins that a
200,000-space name trims in under a second.
`__tests__/notes.test.ts` runs every case of TaskApp's new
`fixtures/task-name-matching-v1.json`, which the native adapter runs too.

### Changed — Notes 0.3.0 rows, and Delete only for a saved note (E3)

`noteRows()` builds the toolkit RecordList's six-field rows, `[id, "",
title or "Untitled", "", "", ""]`, because `mosaic-pkg-notes` 0.3.0 lists
notes with `RecordList`. The controller also sends `noteDeleteLabel`
(TaskApp's new `note-delete-label` slot): "Delete" when the open note is one
the engine has saved, "" for a new note whose id was only minted, so no
Delete button is drawn for it. The same rule as task-mosaic-app.
`__tests__/notes.test.ts` covers both.

### Fixed — a refused note Save is visible, and note drafts are capped (E5)

`saveNote` with an *Attach to task* name that matched no task only called
`console.error`, so the person saw Save do nothing. The controller now sets
`noteError` (TaskApp's new `note-error` slot) to a one-line reason and keeps
the draft as typed; any other event, or the next successful Save, clears it.
This matches task-mosaic-app's native behaviour word for word.

`noteTitleChange` and `noteBodyChange` now refuse an edit past 512
characters (title) or 1 MiB of UTF-8 (body), task-mosaic-app's and Journal's
limits; the draft keeps its last value rather than being truncated. A note
stored over the caps still opens whole and may shrink but not grow. The body
is only UTF-8-encoded when it is long enough that it could be over the cap.
`__tests__/notes.test.ts` covers both, against the real task-wasm engine.

### Fixed — a rejected workspace is never written over

When the engine rejected the saved workspace at startup, the host copied it to
the one fixed recovery record, `workspace/web-corrupt`. A later rejection
replaced that copy, which may have been the real workspace. Worse, if the copy
could not be written, or the saved record could not be read at all, the host
still started fresh and the first edit saved over `workspace/web`, which still
held the rejected record. Either way the data was gone.

The recovery path also never ran with the real engine. `engine.load` reports
a snapshot it cannot read as `{ ok: false, error }` and does not throw, but
both hosts only caught throws. So a rejected record was silently ignored: no
recovery copy was made, the engine stayed empty, and the first edit saved over
the record.

Now:

- `main.tsx` and `webcomponent.ts` treat `load` returning `ok: false` as a
  rejection, so the recovery path below actually runs.
- The rejected record goes to the first free recovery key, `workspace/web-corrupt`
  and then `web-corrupt.1` … `web-corrupt.9`, the same sequence the native hosts
  use for `.corrupt` files. A key that is taken is skipped, never replaced. A
  record already kept is not copied again, so reloading before any edit does
  not use up keys.
- `preserveRejectedWorkspace` returns the key it used, and the warning names it.
- If the copy fails, all ten keys are taken, or the saved record cannot be
  read, the host saves nothing for the rest of the session. The warning says
  so, and `workspace/web` keeps the record.

`__tests__/startup-recovery.test.ts` boots the real Web Components host with
the real engine over in-memory storage and makes one edit. With a free key,
the rejected record lands there and the edit saves normally. With every key
taken, `workspace/web` still holds the rejected record afterwards. The
persistence unit tests cover the key sequence, never replacing, not copying
twice, and refusing when full.

### Changed — the host's stylesheet colours are generated, not copied

`src/theme.ts` used to spell out eight colours from `TaskApp.{light,dark}.msl`
by hand: the page ground, the startup text, alert and font, and the ring and
board accents. Each copy carried the comment "if the .msl changes, change it
here too". Nothing enforced that, so a re-tinted `app-shell` would have left the
ground and the startup screen in the old colour without any error.

The colours now come from `src/theme-tokens.generated.ts`. The task-app
package's `cargo test` writes that module from the stylesheets, using the real
mosstyle front end, and fails while it is stale. To regenerate:
`UPDATE_TASK_APP_HOST_TOKENS=1 cargo test --test host_theme_tokens`.
`theme.ts` no longer contains a stylesheet colour. The one colour it still
authors is the board's `review` accent, which the stylesheet has no part for.

`theme.test.ts` now reads its expected colours from the same tokens instead of
repeating the hex values. It pins which stylesheet colour each host surface uses,
and it now covers `startupChrome` and `applyThemeGround`.

### Fixed — theme tests pass on Node 25

Node 25 enables its own Web Storage by default. Without `--localstorage-file`,
Node's global `localStorage` is a stub with no `setItem`, and it shadows
jsdom's. Three theme-persistence tests failed on Node 25 even though they pass on
CI's Node 22. `vitest.config.ts` now runs with `--no-experimental-webstorage`.
The full suite passes (74/74) on both Node 25.9 and Node 22.

### Fixed — the Web Components lifecycle test has a timeout it fits in

The "drives create, complete, restore, and delete through the emitted
controls" test takes 3.4–4.9 s on CI runners, against vitest's 5 s default
timeout, and timed out once at 5047 ms. It now has its own 30 s budget.

### Added — shared Web Components parity host (#16125)

The React host's presentation controller is now framework-neutral and shared
with a `window.mosaicHost` adapter for the emitted TaskApp Custom Element. A
separate relocatable bundle compiles light and dark themes, boots the real WASM
engine, restores the existing local workspace record, and keeps storage status
truthful. Its generated-control acceptance drives create, complete, restore,
and delete. This bundle gates backend parity in CI and is not published by the
React release lane.

### Added — writing questions into a checklist template (C3c, #14018)

The web host serves the same authoring as `task-mosaic-app`: selecting outline
items, question/step toggling, Add to Yes/No and subtree delete, with the same
rows and props. "Add to Yes/No" deletes the item it created if extending the
branch fails, because this controller has no engine-level rollback. Tested in
`__tests__/checklists.test.ts`.

### Added — the Checklists view (C3b, #14018)

The web host now serves Checklists to the same contract as `task-mosaic-app`
(spec `task-app-checklists-view-v1.md`):

- It appears in the switcher before Timeline, at both tiers.
- **Library:** templates by name, then runs newest first, with progress
  subtitles and ✓/✗ badges.
- **A selected template:** its outline, with *Add item* (numbered with the new
  `setOrder`), Start run and Delete.
- **A selected run:** tick, answer Yes/No (answering again clears it),
  Complete (offered only once complete) and Abandon.
- **Bounds:** 512-character composers, the engine's item cap, and indents
  capped at 16 levels.
- **Guards and runs:** switching project clears the selection, and a calendar
  drop now refuses a key the views do not show. Runs are stamped with an
  injectable `now` (`ControllerInit.now`).
- `__tests__/checklists.test.ts` walks the same scenarios as the Rust tests.
- **The id counter is checked everywhere** (tasks, notes, labels, checklists,
  runs). A stored counter that isn't a safe non-negative integer (NaN, or at
  2^53, where `++` stops advancing) is recovered from the highest id already
  in use. It is never reset to 0, which would reuse ids. Minting fails
  rather than looping once the counter can't advance.

### Added — inert Checklists slots (C3a, #14018)

`TaskApp.mil` gained the Checklists view's slots, and the generated component
types them as required, so the host passes inert values. The view is not
offered on the web until C3b (web parity); its events fall through `apply`
unhandled. The presentation-contract test mirrors the Rust contract's
`checklists` view mapping.

### Changed — `navOptions` is a list of labels (UI86, #15420)

`switcherViews().map(([, label]) => label)`: the toolkit's SegmentedControl
reports the selected view through the kernel's selected state, so the host no
longer appends ", selected" to the showing view's accessible name.

### Changed

- The view switcher's props (#14016). `navOptions` holds
  `[label, accessible-name]` rows in the same order as `task-mosaic-app`,
  with Timeline only for a Full project; `navSelectedIndex` is the showing
  view. The controller handles `showView` by index into the views the
  project offers, and ignores an index it does not offer.

### Fixed

- `vitest.config.ts` now resolves aliases from the ESM-native
  `import.meta.dirname`, so Vite's native config loader no longer warns about
  the unsupported CommonJS `__dirname` global.

- Startup no longer fails to a blank page. The host paints a loading state
  before the first `await` and replaces it with a failure state carrying the
  error detail and an in-place **Try again**, instead of leaving `#root` empty
  with the error only in the console. A 404 on the engine now reports its
  status rather than reaching `WebAssembly.compile` as an error page and
  surfacing as a misleading `CompileError`.

  The states live in `src/startup.tsx` — a real seam with tests, rather than
  glue inside the coverage-exempt `main.tsx`. `vitest.config.ts` had to widen
  its test glob to collect `.tsx` at all: it matched `*.test.ts` only, so a
  component test would have been collected by nobody and silently reported as
  a pass.

### Fixed

- Persistence is no longer silent: the host reports IndexedDB versus volatile
  memory in the app, surfaces background-save failures, and turns rejected saved
  snapshots into a recoverable startup warning. The rejected record is copied to
  the fixed `workspace/web-corrupt` recovery key before normal saves can replace
  `workspace/web`.

### Fixed

- List completion buttons now have state-aware ARIA names that include the
  task name while retaining the compact circle/check visual.

- A blank first-run or legacy root project is now presented as **Inbox**, matching
  `task-mosaic-app`, instead of exposing task-core's internal `project` id.

- The generated web host now completes a strict production TypeScript/Vite
  build after emitting both TaskApp themes. The host's `BUILD` contract runs
  that production build after Vitest, closing the CI gap that previously
  allowed invalid generated React styles and transitive type errors to merge.
- The copied `task-engine.mjs` accessor now has an extension-aware `.d.mts`
  declaration that TypeScript's bundler resolution recognizes.

### Added

- The real `task-wasm` module and web controller now consume the shared TaskApp
  presentation fixture, checking engine state and core slot values at every
  lifecycle checkpoint against the native adapter's identical contract.

- **A proper npm package for the web host.** Previously the host was a set of files
  overlaid onto a generated Vite project; it is now a committed package
  (`package.json`, `vite.config.ts`, `tsconfig.json`, `vitest.config.ts`, `index.html`,
  `BUILD`) with its dependencies and tests under version control. `scripts/build-web`
  now emits only the generated `TaskApp.tsx` component and copies the wasm runtime
  *into* `src/`/`public/`, instead of emitting a whole project and overlaying files.
- **Pluggable local persistence (`src/persistence.ts`).** The whole workspace is
  serialized via the engine's `snapshot()` and stored through the repo's canonical
  `KVStorage` contract (`@coding-adventures/indexeddb`'s `IndexedDBStorage`, with an
  in-memory fallback for private-browsing / SSR / tests). One whole-workspace record
  holds the engine snapshot plus the host-owned session state (row order + id
  high-water mark), so a reload restores the exact session. Writes are fire-and-forget
  after each structural mutation, mirroring the checklist-app pattern.
- **Boot-time restore (`src/main.tsx`).** On start the host opens storage, loads the
  saved snapshot into the engine, and seeds the controller's order/counter before the
  first render — no loading spinner, no lost work across reloads. New ids continue past
  the restored high-water mark so they never collide with loaded tasks.
- **Tests (`__tests__/persistence.test.ts`).** Round-trip the record shape, ordering,
  counter, array-copy isolation, and single-record overwrite semantics under jsdom.

### Verified

- End-to-end in a browser: add tasks, reload the page, and the tasks (with their
  computed schedule and completion state) are still there — driven by the Rust engine
  over WASM and persisted through IndexedDB, with no console errors.
