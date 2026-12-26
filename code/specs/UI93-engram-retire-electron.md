# UI93 — Engram leaves Electron for Mosaic's native hosts

**Status:** proposed (2026-12-25). Only slice 9 (delete the legacy wrapper) is
implemented. D1–D9 are decided (2026-12-25, §10).

**Builds on:**
- [UI38 — native application runtime](UI38-mosaic-native-application-runtime.md),
  which already lists Electron as "wrapped web content; compatibility only;
  never native proof";
- [UI32 — project shells](UI32-cross-backend-project-shells.md),
  [UI47 — host effects](UI47-host-capability-effects.md),
  [UI87 — file effects](UI87-standard-file-effects.md),
  [UI88 — images and rich content](UI88-images-from-app-data.md),
  [UI89 — mobile targets](UI89-mobile-targets.md);
- [Mosaic release state gate v1](mosaic-release-state-gate-v1.md).

**Numbering.** Engram's own specs are unnumbered (`engram-*.md`), and the
[specs README](README.md)'s layer table predates Mosaic. This is mostly a
Mosaic spec: every gap it finds is closed in Mosaic, and the Electron backend
it retires Engram from is Mosaic's. So it takes the next free number in the
Mosaic `UI` series, after UI92.

---

## 1. Motivation and the owner's decision

> "Engram should move off of Electron. Electron is a huge source of security
> critical bugs that I do not have endless amount of time to keep track of."

The owner also set the direction:

- **Mosaic** was written to take over from Electron, providing similar things
  natively on each platform. So the target is a Mosaic host per platform, not
  another third-party desktop framework. What Mosaic lacks for Engram is added
  to Mosaic, not brought in as a new dependency.
- **Venture** will eventually be a drop-in replacement wherever embedded HTML
  is needed (§7).
- The Electron 43.8.1 security patch ships as a stopgap (§9).

---

## 2. Current architecture

### 2.1 Two Electron hosts for Engram

| | Mosaic Engram (released) | Legacy wrapper (not released) |
|---|---|---|
| Path | `code/programs/mosaic/engram-app` | `code/programs/typescript/engram-electron` |
| UI | Mosaic package, emitted as React | `code/programs/typescript/engram-app` (hand-written React SPA) |
| Built by | `scripts/build-electron.sh`, `release-engram.yml` job `build-desktop` | its `BUILD` / `BUILD_windows` |
| Packaging | electron-builder 25.1.8: AppImage, macOS zip, Windows portable exe | `electron-builder.yml`: AppImage, dmg and zip, NSIS and portable |
| IPC | generated preload, two channels | none; loads static files |

This spec is mainly about the first. The second is to be deleted (D5, slice 9).
Its README still describes a tag-push release that `release-engram.yml` no
longer performs. `code/programs/typescript/engram-docs` is a documentation
site with no Electron dependency and is out of scope.

### 2.2 What the Mosaic Electron host is

- **Emitter.** `code/packages/rust/mosaic-package-artifact-builder/src/lib.rs`
  has `Backend::Electron`, which writes `package.json`, three tsconfig/README
  files, `electron/main.ts` and `electron/preload.ts`. It pins `electron`
  43.8.0, `concurrently` 10.0.4 and `wait-on` 9.0.10, and takes `vite` (7.3.8)
  and the React pins from `code/packages/rust/mosaic-emit-react/src/pipeline.rs`.
  The renderer is the React backend's output.
- **Main process.** One window, 1180×820, minimum 760×560;
  `contextIsolation: true`, `nodeIntegration: false`; quit on last window
  closed except on macOS. It loads an optional `electron/host.js`.
- **Preload.** `window.mosaicHost` with `platform`, `getProps` and
  `handleEvent`, over `mosaic:get-props` and `mosaic:handle-event`.
- **Engram's host.** `host/electron/host.js`, about 400 lines, installed by
  `[host_assets]` in `mosaic-package.toml`: engine, persistence, import and
  export dialogs, status messages.
- **Engine.** Rust compiled to wasm (`code/packages/rust/engram-wasm`):
  `engram_engine.wasm` plus the `engram-mosaic-host-wasm.mjs` loader, copied
  twice, into `dist/` for the renderer and `electron/` for the main process.
  The script checks that both copies are inside `app.asar`.
- **Packaging.** `build-electron.sh` injects `electron-builder` 25.1.8,
  `@electron/asar` 4.3.2, a `glob` override and the `build` block, installs
  from `npm/electron/package-lock.json` with `--ignore-scripts`, and fetches
  the Electron runtime against the pinned checksums.
- **Not present.** No auto-update (`--publish never`, no updater package), no
  signing, no file associations, no custom menu, no installer.

**A defect found while writing this.** `host.js` imports and exports Anki
packages by running an `engram-host-cli` binary beside itself.
`build-electron.sh` neither builds nor copies that binary, and the
electron-builder `files` list does not include it (only
`scripts/build-all.ps1` installs it). The same is true at tag
`engram-v0.4.0`. From the source, Anki import and export in the released
Electron builds answer "Engram native sidecar not found". This was not
reproduced on a built app. It does not change the plan, but it means the
native builds are already ahead of Electron on these two features.

### 2.3 What is shared between hosts

- The Mosaic sources (`src/EngramApp.mil`, `.mll`, `.touch.mll`, `.msl`) and
  the `mosaic-pkg-*` components: all hosts.
- The Rust core `engram-core` and `engram-anki-package`: all hosts.
- The application adapter `code/packages/rust/engram-mosaic-app`: Qt, SwiftUI,
  Compose, Flutter. Each adds only a file-effect handler under `host/`.
- `code/packages/rust/engram-capi`: XAML only (`host/xaml/MosaicHost.cs`).
- `engram-wasm`: the web build and Electron.

---

## 3. The Mosaic hosts that exist

"Published" means a payload of Engram built by the current
`.github/workflows/release-engram.yml`. The newest release, `engram-v0.4.0`,
carries web, Electron and Compose payloads only.

| Mosaic host | Platforms | Engram payload | What CI proves today | Third-party footprint and toolchain |
|---|---|---|---|---|
| Compose | Linux, macOS, Windows; Android | published for 3 desktops | Linux emit and tests on pull requests (`ci.yml` `mosaic-linux-runtime`), Android emulator; release builds Linux and Windows on pull requests and runs the upgrade and recovery gate on each published OS | Gradle: Compose 1.11.1, Kotlin 2.3.21, JNA 5.19.1, kotlinx-serialization 1.11.0; a JVM (Temurin 21) is **shipped in the payload** |
| SwiftUI | macOS; iOS, iPadOS | macOS zip | `ci.yml` `build` job (macOS and iOS simulator); release job on dispatch only | no third-party packages found in the emitter; Xcode/Swift |
| Flutter | Linux, macOS, Windows (mobile not built for Engram) | published for 3 desktops | Linux emit and tests; release gate | Flutter 3.44.0 (ships its engine), pub `ffi`, `file_selector` |
| Qt | Linux, macOS, Windows | macOS zip only | Linux emit and compile; release gate on macOS | Qt 6 (Homebrew version in release, not pinned), C++ compiler; ships Qt, including QML's JavaScript engine |
| XAML (WinUI 3) | Windows | **not published** | release job `build-xaml`, `continue-on-error`, not in `publish.needs`; no Engram emit step in `ci.yml` | .NET SDK 9.0.319, NuGet `Microsoft.WindowsAppSDK` and `Microsoft.Windows.SDK.BuildTools` |

Specs: [UI21](UI21-mosaic-emit-qt.md) (Qt), [XAML](mosaic-emit-xaml.md),
[UI32](UI32-cross-backend-project-shells.md) (project shells for all),
[UI38](UI38-mosaic-native-application-runtime.md) (runtime and the completion
bar), [UI87](UI87-standard-file-effects.md) (shared per-OS file libraries).

---

## 4. Security surface

Measured from the committed locks on `origin/main`, or quoted from a named
source. Nothing here is estimated.

| | npm lock entries | Runtime shipped |
|---|---:|---|
| `npm/electron` | 562 (452 distinct names) | Chromium and Node.js, inside Electron |
| `npm/web` | 148 | none (the user's browser) |
| Native hosts | 0 | see §3 |

- **Advisories.** `npm audit` was not run for this spec. The description of
  PR #22735, which merged the `vite` fix, reports 22 remaining findings on the
  Electron chain (4 critical, 15 high, 3 moderate), including `electron`
  43.8.0 itself (GHSA-jr5w-w6x2-84p9), and 0 on the web lock.
- **Upkeep.** Dependency or security commits touched the Electron lock in
  #16462, #18116, #18126, #20654, #22711 and #22735 between 2026-10-02 and
  2026-12-25. Some of these also served the web lock.
- **Native hosts.** Advisory counts for Maven, pub, NuGet and Qt were **not
  measured**, and no comparison of counts is claimed. None of them is free of
  upkeep: Compose ships a JVM and Skia, Flutter ships its engine, Qt ships its
  frameworks. No Engram native host loads web content or runs application code
  in a browser engine.
- **Lock coverage.** No Gradle verification metadata, `pubspec.lock` or NuGet
  lock file for Engram's emitted projects was found. The Electron lane pins by
  integrity hash; the native lanes pin direct versions at most. Moving off
  Electron must not be read as moving to a more tightly pinned build. Slice 6
  addresses this.

---

## 5. Target

### 5.1 Decided (D1): one Mosaic host per platform

| Platform | At the switch | End state | Why |
|---|---|---|---|
| macOS | SwiftUI; Compose stays until SwiftUI passes slice 3 | SwiftUI | the platform's own toolkit, no third-party packages found, engine inside the app |
| Windows | Compose | XAML | Compose is published and gated today; XAML is the platform's toolkit but not yet publishable |
| Linux | Compose | Compose | published, gated, scrolls; Linux has no single platform toolkit |

The switch does not wait for XAML, or for Venture.

Other published hosts (D8): no new Qt builds are published; Qt keeps being
emitted in CI, and existing downloads stay up. Flutter payloads keep being
published until the switch, where Flutter is reviewed (slice 5).

### 5.2 Alternatives

These were weighed for D1.

| Choice | For | Against |
|---|---|---|
| Compose on all three | one host to maintain; already shipped in v0.4.0; least work | ships a JVM everywhere; not the platform toolkit on macOS or Windows |
| Flutter on all three | one host; published lane for three OSes | ships its own engine and renderer; pub dependencies |
| Qt on Linux (or all) | native code, no managed runtime | screens do not scroll; only macOS is deployed; Qt is unpinned; Qt's licence terms need a look before wider shipping |
| XAML on Windows at the switch | platform toolkit at once | still on `engram-capi` with its own host; not in `publish.needs` |

### 5.3 What Mosaic still lacks for Engram parity

1. A way to adopt a previous state file (§6, item 8). This blocks the switch.
2. A minimum window size. An initial size can already be declared
   (`[app]`, [UI32](UI32-cross-backend-project-shells.md) §2.4); Engram does not
   declare one, and Flutter is not listed among the hosts that honour it.
3. XAML: the standard runtime for Engram, and a publishable payload.
4. Reproducible dependency pins for the native build projects.

Not needed for the switch: a single-file desktop package (AppImage, portable
exe), because zips are enough (D3); and scrolling on Qt, because no new Qt
builds are published (D8).

### 5.4 The web build

`npm/web` **should stay**. It is the deployed site (`deploy-engram.yml`) and a
release payload, ships no runtime, and shares the engine. It keeps a React and
Vite dependency surface, which this spec does not remove. Vite stays in the
repository because of this build and others; removing Electron does not
remove Vite.

---

## 6. Feature-parity checklist

Every row is something the Mosaic Electron host does, on purpose or because
Chromium does it. "Verify" means no evidence either way was found.

| # | Electron behaviour | Native hosts today | Action |
|---|---|---|---|
| 1 | Window 1180×820, minimum 760×560, titled | Engram declares none; opens at 800×600. No minimum size exists in Mosaic | declare it; Mosaic gap for the minimum; lands before the switch (slice 4, D6) |
| 2 | Close quits (not on macOS); dock reopen | platform default | verify |
| 3 | Props and events cross a host bridge | standard Mosaic runtime | done, except XAML |
| 4 | Engine runs in the app | `engram-mosaic-app` library | done, except XAML |
| 5 | First launch loads a demo deck | the adapter's default is a new, empty session | verify; match or decide |
| 6 | State saved after each successful event | generated hosts persist snapshots | verify in slice 3 |
| 7 | Unreadable state copied to `.corrupt` … `.corrupt.9`; saving off if that fails | Compose has the same ten names; release gate checks the first | verify other hosts and the failure case |
| 8 | **State at `~/.engram/mosaic-snapshot.v1.json`** (bare JSON) | a `mosaic-state.v1.json` envelope in the per-OS data directory; the old file is never read | **Mosaic gap (slice 2)** |
| 9 | `ENGRAM_SNAPSHOT_PATH` override | `MOSAIC_APP_STATE_PATH` | document |
| 10 | Import `.apkg`/`.colpkg` through a dialog and merge (see §2.2 defect) | per-host handlers, 256 MiB limit | verify merge (slice 3) |
| 11 | Export dialog, name from the deck, `.apkg` appended | per-host handlers | verify (slice 3) |
| 12 | Status banner with error detail; cancel is reported | shared status slots | verify (slice 3) |
| 13 | Every screen scrolls | all but Qt (`engram-anki-parity-plan.md` §5.3) | none for the switch: no new Qt builds are published (D8) |
| 14 | Ctrl/Cmd+Enter saves a note | `DraftEditor` | verify per host |
| 15 | Copy, paste, select all, undo in text fields; context menu; zoom; spellcheck (Chromium defaults) | platform text fields | copy, paste, select all and undo must be verified before the switch; zoom, spellcheck and the context menu may follow, noted in the release notes (D6) |
| 16 | Screen reader access to all controls | semantics gates on some hosts | verify on each chosen host |
| 17 | Default theme and touch layout | emitted by each host | verify |
| 18 | AppImage, macOS zip, portable exe | zips of application directories | zips are enough (D3) |
| 19 | Anki card text drawn as plain text | the same | parity; see §7 |

Electron has **no** auto-update, signing, installer or file association in the
Mosaic lane, so none is required. The dmg and NSIS targets exist only in the
legacy wrapper.

---

## 7. Venture and embedded HTML

**No parity item needs embedded HTML.** No Engram build, Electron included,
renders card HTML or images: the card face is plain `Text`
([engram-latex-rendering](engram-latex-rendering.md) §0). So no slice in §8
depends on Venture.

Venture in the repository today is a browser **program**
([BR01](BR01-venture-browser.md) says "not a library"), with a
[completion roadmap](BR02-venture-completion-roadmap.md) whose gaps include no
HTTPS, no JavaScript, no Linux text backend and page content not exposed to
screen readers. No embeddable component or API was found, and the owner's aim
for Venture as a drop-in HTML view was not written down in any spec when this
one was drafted. This spec does not guess its interface. A one-paragraph
statement of the aim will be added to BR02 in a separate change, without
designing an interface; its wording is the coordinator's draft, for the owner
to confirm (D4).

Later rich content, beyond parity:

| Feature | End state | Interim |
|---|---|---|
| Images in cards, image occlusion | UI88 blocks; does not need HTML | plain text, as now |
| `[latex]` images | UI88 blocks (LaTeX plan tier 1) | raw markup, as now |
| Anki card templates with HTML and CSS | Venture, when ready | UI88 plain blocks; styling lost |
| MathJax `\(…\)` | Venture or an in-repo renderer (LaTeX plan §4) | raw source |
| Markdown or HTML preview | Venture, when ready | not offered |

The sequencing rule (D4): wait for Venture rather than build a rich-content
path that Venture would later replace. UI88 chose blocks over HTML in the host
partly to avoid five HTML renderers; Venture could change that trade-off, and UI88
should be revisited when Venture offers an embeddable view. No webview and no
HTML rendering dependency is added in the meantime.

---

## 8. Migration slices

Each slice is one small pull request. A negative control is a planted fault or
bad input that the slice's check must reject, run as an automated test against
fakes or a temporary copy.

### Slice 1: the ratchet (can land first)

**Files:** `code/scripts/electron_exit_policy.py` and its tests, modelled on
`vitest_legacy_policy.py`; one shard per manifest still allowed to use
Electron, in `code/specs/data/electron-legacy/`; one `ci.yml` step.

Names covered: `electron`, `electron-*` (including `electron-builder`) and
`@electron/*`, in any dependency field or override, resolved through aliases
and `file:` edges as `third_party_dependency_policy.py` does. It also checks
the Mosaic emitter's and `build-electron.sh`'s injected dependencies, which
are not manifests.

**Acceptance:** passes on main with today's set; the set can only shrink.
**Negative controls:** a new manifest declaring `electron` fails; an
`npm:electron@x` alias fails; `electron-updater` added to an allowed manifest
fails; a new shard absent from the base ref fails; a shard whose manifest no
longer uses Electron fails.

### Slice 2: adopt the Electron state file (Mosaic)

**Files:** a spec amendment to UI38; the generated hosts in
`mosaic-app-bindings/templates/`; a legacy-state entry in Engram's manifest.

A package names an older state location and how to wrap it. On first launch
with no Mosaic state, the host reads it through a narrow injected reader and
restores it as a version-1 snapshot. `engram-mosaic-app` already accepts a
bare collection as version 1, and both paths use `EngramSession`'s loader, so
the shapes are expected to match; a captured Electron file must prove it. The
old file is never written or deleted.

**Acceptance:** a captured `~/.engram` file opens on each chosen host with its
decks, cards and schedule intact, added to the release state gate.
**Negative controls:** an existing Mosaic state is never replaced; a damaged
old file is left byte for byte and reported, and the app does not save over
anything; a second launch does not import again.

### Slice 3: prove parity on the chosen hosts

**Files:** `engram-app/conformance/`, the handlers in `host/`, `ci.yml`,
`release-engram.yml`.

Rows 5–7, 10–12 and 14–17 of §6.

**Acceptance:** an Anki fixture imports, merges, exports and re-imports on
Compose and SwiftUI; each row is marked done with its test.
**Negative controls:** a package over 256 MiB and a malformed one are refused
with the collection unchanged; a cancelled dialog changes nothing; a build
with the runtime library removed fails the lane.

### Slice 4: window size

Required before the switch (D6).

**Files:** `engram-app/mosaic-package.toml` (`initial-window-width` 1180,
`initial-window-height` 820); `mosaic-package-manifest` and
`mosaic-package-artifact-builder` for a new minimum size (760×560); UI32 §2.4.

**Acceptance:** each chosen host opens at the declared size and honours the
minimum. **Negative controls:** a zero, half-declared or minimum-above-initial
size fails at manifest parse.

### Slice 5: switch the release lane

Needs slices 2, 3 and 4. Slice 2 must land first, so that no user's data is
stranded (D7).

**Files:** `release-engram.yml` (remove `build-desktop`, its `publish.needs`
entry and its release notes; do the same for `build-qt` if D8 has not already
removed it, keeping Qt emitted in CI; correct the stale `engram-capi` wording),
`code/scripts/engram_release.py` and its test (`DESKTOP_TARGETS`).

The macOS Compose payload is dropped only once SwiftUI passes slice 3 (D1).
Existing downloads, Qt's included, stay up (D8).

At the switch, review Flutter: keep it if it passes the §6 parity checks,
otherwise stop publishing it, as D8 does for Qt.

**Acceptance:** a dispatch publishes no Electron or Qt payload; every desktop
OS has a gated native one; the notes say how existing users' data moves, and
name any of zoom, spellcheck and the context menu still missing (D6).
**Negative controls:** `publish` fails if a chosen host's payload is missing,
or if an `engram-desktop-*` file or a Qt payload is present.

### Slice 6: pin the native builds (Mosaic)

**Files:** `mosaic-package-artifact-builder`, committed lock or verification
data for Engram's chosen hosts.

**Acceptance:** release builds resolve only locked, hash-checked
dependencies. **Negative controls:** a changed hash and an unlocked new
dependency each fail the build.

### Slice 7: delete Engram's Electron host

**Files to remove:** `engram-app/host/electron/`, `scripts/build-electron.sh`,
`npm/electron/`, the `electron` entry in `[host_assets]`.
**Files to edit:** `scripts/build-all.ps1`, `scripts/build-native.sh`
comments, `scripts/npm-lock.sh` if it becomes single-use, `tests/npm_lockfiles.rs`,
`tests/package_compiles.rs`, `tests/snapshot_quarantine.rs`,
`mosaic-package-artifact-builder/tests/engram_npm_lockfiles.rs`, README,
CHANGELOG shard, the Electron shard from slice 1.

Only assertions about the deleted host go. Assertions about other hosts in the
same tests stay.

`tests/npm_lockfiles.rs` has `INSTALL_SCRIPT_PACKAGES = ["@swc/core",
"esbuild", "fsevents"]`, which the web lock still needs. There is no
`electron-winstaller` entry on main. If the stopgap patch adds one, this slice
removes it.

**Acceptance:** the engram-app and artifact-builder suites pass; the web build
is unchanged. **Negative control:** the slice 1 gate fails if the deleted
manifest entry is restored.

### Slice 8: delete the emitter's Electron backend (deferred, D2)

Deferred until Venture Browser has a non-Electron host. Engram's exit is
complete with slices 1–7.

**Files:** `mosaic-package-artifact-builder` (`Backend::Electron`, the
`build_electron_*` functions and tests), `mosaic-compile/src/main.rs`,
`venture-browser` (`mosaic-package.toml`, `scripts/`, tests, its Electron
interaction gate; the React gate stays), UI32, UI38's table, READMEs.

Venture Browser emits the Electron backend too, which is why this waits.

**Acceptance:** `--backend electron` is refused by name; React output is byte
identical. **Negative controls:** the unknown-backend test; a React golden
comparison that fails on any change.

### Slice 9: delete the legacy wrapper (D5)

Queued as local work, to follow the merge of this spec (PR #22753). The wrapper
was never released. `code/programs/typescript/engram-app` stays for now.

**Files:** `code/programs/typescript/engram-electron/`, its slice 1 shard, and
references to it in `engram-app/README.md`. The old SPA is not deleted.

**Acceptance:** the build tool plans no missing package. **Negative control:**
the slice 1 gate rejects the manifest if it returns.

**Done, ahead of slice 1.** The wrapper is deleted. There was no slice 1 shard
to delete, and no gate to run the negative control against. Slice 1 must not
list this manifest in its starting set; its "new manifest declaring `electron`
fails" control then covers the wrapper returning. §2.1 and the §10 table
describe the repository as it was when this spec was written. The slice also
removed the engram-docs "Desktop (Electron)" instructions, which ran the
wrapper.

---

## 9. Interim policy

Until slice 7 lands, for Engram's Electron shell:

- security advisories only;
- no feature work;
- no major version bumps;
- no new Electron feature releases (D7). Security-patch releases of the
  existing Electron payload are allowed.

Exception: a security fix for a dependency that cannot be dropped may cross a
major version (owner rule 2026-12-25). For example, `tar` 8.x in the Engram
lockfiles. Each such bump gets an issue to drop the dependency (#22979 for
`tar`).

The owner approved the Electron 43.8.1 patch as a stopgap. The
electron-builder 26 bump was deliberately **not** taken: Engram's lock stays
on 25.1.8. At the time of writing, main still pins Electron 43.8.0.

The §2.2 sidecar defect is not a security fix, so this policy leaves it alone
and the switch resolves it. So far it has only been read from the source, so
it is to be reproduced before any release that changes the payload.
Security-patch releases are exempt: a pre-existing defect must not hold up a
security fix (D7).

---

## 10. Decisions

Decided 2026-12-25 by the coordinator, under the owner's rule not to wait on
open decisions: take the most reasonable one, and reverse it if it proves
wrong. D4's wording, D8 and D9 are reported to the owner as updates.

1. **D1. Hosts.** Accept §5.1: SwiftUI on macOS, Compose on Linux and Windows,
   XAML on Windows later. Keep Compose on macOS until SwiftUI passes slice 3.
   *Why:* each platform gets its own toolkit where that toolkit can ship, and
   macOS keeps a working payload until SwiftUI has proven parity.
2. **D2. Mosaic's Electron backend.** Engram's own use goes in slices 1–7.
   Slice 8 is deferred. *Why:* Venture Browser still emits the backend, and
   removing Engram's use does not depend on removing it.
   *Revisit when:* Venture Browser has a non-Electron host.
3. **D3. Package format.** Zips are enough. *Why:* the native hosts already
   publish zips of application directories, so the switch does not wait on new
   packaging work.
4. **D4. Venture.** Engram waits for Venture; no webview is added now. A
   one-paragraph aim for an embeddable view goes into BR02, in a separate
   change, without designing an interface. **The wording is the coordinator's
   draft, for the owner to confirm.** *Why:* no parity item needs embedded
   HTML, and a webview now would be a path Venture later replaces.
5. **D5. `engram-electron` and `typescript/engram-app`.** Delete only the
   `engram-electron` wrapper, as local work after this spec merges (slice 9).
   `typescript/engram-app` stays for now. *Why:* the wrapper is unreleased and
   is the part that carries Electron.
6. **D6. Gaps accepted at the switch.** Window size lands in slice 4, before
   the switch. Copy, paste, select all and undo must be verified. Zoom,
   spellcheck and the context menu may follow, noted in the release notes. *Why:* editing cards
   depends on the first group; the second can arrive later without risking
   data.
7. **D7. Electron payloads now.** No new Electron *feature* releases.
   Security-patch releases of the existing Electron payload are allowed,
   including the owner-approved 43.8.1 stopgap (PR #22755). Reproduce the
   sidecar defect (§2.2) before any other release that changes the payload;
   security-patch releases are exempt, because a pre-existing defect must not
   hold up a security fix. Slice 2 lands before slice 5. *Why:* the owner explicitly approved shipping the
   stopgap; blocking `publish` would freeze every Engram release, Compose
   included, until slice 5; and data is never stranded between the two hosts.
8. **D8. Other published hosts.** Stop publishing new Qt builds, keep Qt
   emitted in CI, and leave existing downloads up. Flutter stays until the
   switch, where it is reviewed: keep it if it passes the §6 parity checks,
   otherwise stop publishing it (slice 5). *Why:* this cuts release upkeep while withdrawing nothing.
   *Reversible:* Qt is still emitted, so publishing can be turned back on.
9. **D9. Other Electron apps** (below). `journal-app`'s Electron shell is
   retired, since the Mosaic Journal replaces it. `todo-app` and
   `visicalc-electron` are frozen. *Why:* only the journal has a known
   replacement. *Revisit:* decide the two frozen apps after Engram's slice 7.

### Other Electron users

| Path | Declares | Decision |
|---|---|---|
| `code/programs/typescript/engram-electron` | electron, electron-builder | delete (D5, slice 9) |
| `code/programs/typescript/journal-app` | electron, electron-builder | retire the Electron shell; the Mosaic Journal replaced its release (D9) |
| `code/programs/typescript/todo-app` | electron, electron-builder | frozen; no release workflow found; decide after slice 7 (D9) |
| `code/programs/typescript/visicalc-electron` | electron | frozen; no release workflow found; decide after slice 7 (D9) |
| `code/programs/mosaic/venture-browser` | Mosaic Electron backend | kept until it has a non-Electron host (D2) |

---

## 11. Risks and open questions

- **Data loss at the switch.** Without slice 2 an Electron user opens an empty
  collection. Users of the web or XAML host are a separate case; XAML shares
  `~/.engram`, so slice 2 must cover it when XAML moves to the runtime.
- **Unsigned apps.** macOS and Windows warn on native builds as on Electron.
- **macOS CI is scarce.** SwiftUI release builds run only on dispatch, so a
  regression can surface late.
- **Surface moved, not removed.** A JVM still needs security updates. Someone
  must watch Maven and JDK advisories, and no gate for that was found.
- **Download size.** The release notes say Compose payloads are larger than
  the Electron ones.
- **Open:** whether any released user has Electron data worth migrating. The
  answer does not change slice 2's safety rules.
- **Open:** Windows and Linux accessibility of the chosen hosts was not
  checked for this spec.
