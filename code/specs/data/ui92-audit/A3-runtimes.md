# A3 — Mosaic runtimes, host bindings, flux libraries and app crates

Auditor scope (read-only, repo at `aade1bf9c6`, 2026-12-21):

- Rust runtime spine: `mosaic-app-runtime`, `mosaic-app-capi`, `mosaic-app-wasm`,
  `mosaic-app-bindings` (generator + 5 native host templates + web loader),
  `mosaic-app-conformance`, `mosaic-ios-project`, `mosaic-microbenchmark`.
- Flux libraries: `cpp/mosaic-flux-qt`, `csharp/Mosaic.Flux`, `dart/mosaic-flux-flutter`,
  `kotlin/mosaic-flux-compose`, `swift/mosaic-flux-swiftui`,
  `typescript/mosaic-flux-{html,react,webcomponent}`.
- App crates: `task`, `journal`, `engram`, `visicalc`, `photo-picker`, `spice` `-mosaic-app`.
  Sampled in depth: **task-mosaic-app** and **engram-mosaic-app**; journal sampled for its
  clock/wasm seam; the other three sampled by grep for effects, limits, manifests.
- Specs read: UI38 (whole), UI47 (whole), UI48 (outline + §7.12), mosaic-release-state-gate-v1
  (whole outline, gaps), UI33 (flux sections, by grep).

Commands actually run (CARGO_TARGET_DIR in the scratchpad, repo untouched):

```
cargo test --locked -p mosaic-app-runtime -p mosaic-app-capi -p mosaic-app-wasm -p mosaic-app-conformance
  -> runtime 21 ok, capi 7 ok, conformance 8 ok, wasm 0 tests
cargo test --locked -p mosaic-app-bindings -- --nocapture
  -> lib 46 ok; compose_effect_completion "2 passed" while printing
     "skipping Compose effect acceptance: kotlinc or java unavailable";
     qt_effect_completion "1 passed" while printing "skipping ... Qt6 Core unavailable";
     swift_effect_completion 0 tests (cfg macOS); flutter(1), flutter_platform(1),
     xaml(1), xaml_platform(1) actually executed (dart and dotnet present here).
cargo test --locked -p task-mosaic-app -p engram-mosaic-app -p photo-picker-mosaic-app
  -p visicalc-mosaic-app -p journal-mosaic-app -p mosaic-ios-project
  -> task 56, journal 66, engram 31+2+1, visicalc 17, photo-picker 9, ios-project 16; all ok
```

---

## 0. Executive summary (ranked)

1. **The host half of the state/effect model is implemented six times by hand, with no shared
   executable contract.** The Rust half (runtime + C ABI + wasm bridge) is one model, small and
   well tested. But everything a host must do — load the library, encode envelopes, keep the
   sequence counter, apply revisions, route/defer/fail-sweep effects, persist and quarantine
   state, report the environment, validate file names, run pickers — is hand-written per
   language in `mosaic-app-bindings/templates`: Compose 2,499 LOC, SwiftUI 2,698, Qt 2,197,
   XAML 2,923, Flutter 3,739, web `.mjs` ~500. Same policy tables are copied six times (e.g. the
   executable-extension deny list `"hta"` appears in compose/MosaicFileEffects.kt,
   swiftui/MosaicPlatformEffects.swift, xaml/MosaicPlatformEffects.cs,
   flutter/mosaic_platform_effects_core.dart, qt/MosaicPlatformEffects.cpp,
   mosaic-app-wasm/js/mosaic-file-effects.mjs). The CHANGELOG.d shows the cost: repeated
   "on every host" fixes (00240 plain-name rule, 00440 device names, 01080 quarantine never
   overwrites, 01085 XAML-only follow-up). There is **no shared, data-driven conformance
   corpus**: no `.json` vectors exist under `conformance/` or `tests/`; each host harness is a
   separately written program with different coverage (only the Qt effect driver exercises the
   `cancelled` outcome — swift/compose/flutter/xaml drivers have 0 occurrences of "cancel";
   Qt and SwiftUI conformance programs never send `failEnvironment`).
2. **Skip-as-pass in execution evidence.** 4 of the 6 host execution tests in
   `mosaic-app-bindings/tests/*.rs` `eprintln!("skipping ...")` and `return` when a toolchain is
   missing, and cargo reports them **passed** (observed locally for Compose and Qt). Only
   `flutter_platform_effects.rs` has a `MOSAIC_REQUIRE_DART` fail-closed switch. The BUILD file
   runs these as plain `cargo test`, so whether they executed in a given CI run is not
   recorded. VER00 forbids calling a missing check passed.
3. **Ambient host services in "pure" crates, with under-declared manifests.**
   task (`src/lib.rs:288`), engram (`src/lib.rs:273`) and journal (`src/lib.rs:1150`, wasm
   import `journal.now_ms` at `:1162`) read the wall clock directly, via three different ad-hoc
   seams, instead of the UI38 §6 `time` effect or an injected clock. `journal-mosaic-app/
   required_capabilities.json` declares `capabilities: []` while its own justification says it
   reads the clock (schema has a `time` category). task, engram, visicalc, photo-picker have no
   `required_capabilities.json` at all. Flux libraries (8 packages) have none either, yet write
   to stdout/stderr/console and read clocks (§9).
4. **Production hosts load native code from an environment variable.** Every native host
   honours `MOSAIC_APP_LIBRARY` before the bundled runtime (qt/MosaicHost.cpp:55,
   swiftui/MosaicRuntimeHost.swift:153, compose/MosaicRuntimeHost.kt:954,
   xaml/MosaicRuntimeHost.cs:729, flutter/mosaic_host.dart:631 desktop only), and Qt falls back
   to bare `libmosaic_app.so` / `mosaic_app` via the system search path (DLL-planting class).
   XAML also writes profiles to `MOSAIC_PROFILE_PATH` from the environment (xaml:22). These are
   test seams shipped as production defaults; under a sandboxed/hardened app they are a
   code-injection route that the platform's own DYLD/LD stripping does not cover.
5. **C ABI unsafe is sound-looking but unaudited.** 22 `unsafe fn`/`unsafe extern "C"` in
   `mosaic-app-capi/src/lib.rs`, 7 `# Safety` doc sections, **0 `// SAFETY:` comments**, raw
   pointer ops inside unsafe fns with `unsafe_op_in_unsafe_fn` not denied, no Miri/ASan job
   for capi (grep of workflows: none). Handles are untyped `void*` with no tag, so a stale or
   foreign handle is UB; there is no statement on thread affinity in `mosaic_app.h` (Qt host
   asserts thread itself; others do not document it). Panics are contained per call and poison
   the handle (good, tested: `contains_panics_and_poisoned_handles_cannot_continue`), but **no
   host harness ever drives a panic/poisoned status through a real binding** (grep for
   panic/poison in conformance + drivers: no files).
6. **Wasm bridge diverges from the C ABI on faults.** `mosaic-app-wasm` has no panic
   containment: a panic traps the whole module and the JS loader marks *all* instances failed
   (`mosaic-host.mjs:37,54`), versus per-handle poisoning natively. It has 0 Rust tests; its JS
   tests run only in `visicalc.yml` (path-scoped). Per-buffer cap is 64 MiB but total live
   buffers are unbounded (`alloc` can be called repeatedly).
7. **Contract checks that UI38 puts in the runtime live in N emitters instead.** UI38 §4:
   "props must validate against the package's exported root component contract; event names
   and payloads must validate against its exported emits". The runtime validates neither
   (`mosaic-app-runtime/src/lib.rs` has no schema/prop validation); "missing required MIL
   prop" checks are emitted by 8 separate `mosaic-emit-*/src/pipeline.rs` and the Qt host
   template. Apps validate events by hand: task-mosaic-app has 71 string-literal match arms.
8. **Flux libraries are a superseded, duplicated layer.** UI38 says it supersedes UI33's
   target-language application layer, but UI33 still says "Status. Canonical" and the 8 flux
   READMEs do not say superseded. Only consumer outside their own dirs:
   `code/programs/kotlin/visicalc-compose` (build.gradle.kts:42). `mosaic-flux-html` and
   `mosaic-flux-webcomponent` have byte-identical `store.ts`, `middleware.ts`, `devtools.ts`,
   `selector.ts`, `dom.ts` (md5 equal) and identical `dom.test.ts`. Six ports share no
   conformance vectors and already diverge (C++ has a thread-local re-entry guard; others
   don't). 7 monkey-patch allowlist entries are in flux TS tests (`vi.spyOn(console, …)`).
9. **Spec/backlog hygiene.** UI38 §11 is a 300-line mutable checkbox backlog in markdown
   (CLAUDE.md rule 9). It is stale: "[ ] Implement WebAssembly exports" is implemented
   (`mosaic-app-wasm`); §6 still says protocol v1 "does not implement that channel"; UI47 §8.4
   closes with "The existing runtime still has no completion channel" while its own status
   header says steps 1–5 are done; UI38 says visible WinUI launch is ungated while CI now runs a
   UIA smoke (`code/scripts/taskapp-xaml-smoke.ps1`).
10. **App crates are god-files that export global C symbols from their rlib.** task
    `src/lib.rs` 4,838 LOC (2,617 prod; `props()` 247 lines, `dispatch_inner` 173), spice
    3,556 + 3,362, journal 2,953, engram 1,665. Every app's rlib unconditionally emits
    `#[no_mangle] mosaic_app_*` (task:2616, journal:1507-1508, engram:811, …), so two app crates
    (or app + conformance) cannot link into one binary; the "app logic" block and the "ABI
    boundary" block are fused.

---

## 1. The state/effect model (extra question 1)

### 1.1 What the model is

```
 native control ──semantic Event{protocolVersion, sequence, name, payload}──▶
   generated host (per language)  ──C ABI JSON bytes──▶ mosaic-app-capi ──▶ MosaicRuntime<A>
                                                                             │ validates version,
                                                                             │ sequence, effect ids,
                                                                             │ pending set, poison
                                                                             ▼
                                                                         MosaicApp (Rust app)
   ◀── Update{revision, props, effects[{id,kind,payload,delivery}], announcements} ──
   host applies props atomically; for each effect:
      Notify  -> fire and forget
      Await   -> handler (package [host_effects] / platform library) -> later
                 mosaic_app_complete_effect(id, {ok|cancelled|failed}) -> new Update
      unanswered Await at settle -> host "fail sweep": completes as failed
                 ("no host handler answered effect N", qt/MosaicHost.cpp:846)
   persistence: host calls mosaic_app_snapshot after a revision moves, writes
                {"schema","version","bytes":[ints]} atomically to a per-user file,
                quarantines unreadable files as .corrupt[.1-.9]
   environment: host observes size class/orientation/pointer/scheme and sends
                event "environmentChanged" (UI48), deduped, invalid ones held back
```

Rust side (one implementation, `mosaic-app-runtime/src/lib.rs`):

- `MosaicApp` trait (lines 67-112): `start`, `dispatch`, `snapshot`, `restore`,
  default-`Unsupported` `complete_effect`, default-ignore `environment_changed`.
- `MosaicRuntime<A>` (464-777) enforces: protocol 1|2 (`validate_protocol`), strictly
  consecutive `sequence`, one revision per accepted start/event/restore/completion, overflow
  checks (`checked_add`), effect id monotonic and `<= MAX_EFFECT_ID` (2^53-1, so JS doubles
  cannot alias ids), Await forbidden on v1, `PendingEffects` refusal of snapshot/restore
  (UI47 §8.1), poisoning when the *app* emits invalid effects after mutating state.
  Application errors consume neither sequence nor revision (app must roll back itself).
- Effect ids are **minted by the app** and validated by the runtime; the runtime does not
  allocate them. Each app carries its own `next_effect_id` (conformance, engram, photo-picker,
  visicalc, spice, journal).
- Snapshot is opaque bytes + `schema` + `version`.

So: **one model in Rust, implemented N times on the host side.** The Rust contract is
consistent across C ABI and wasm except for fault handling (§3.3).

### 1.2 Effects actually in use

| App | Effects | Kinds |
|---|---|---|
| task | 0 | none (persistence is host snapshot, clock is direct) |
| journal | 2 | `files.save` |
| engram | Await+Notify | `importAnki`, `exportAnki` (Await), `openCard` (Notify) — app-specific kinds |
| visicalc | Await | `files.open`, `files.save` (16 MiB cap, `lib.rs:19`) |
| photo-picker | Await | `files.open` |
| spice | Await | `files.open`, `files.save` |

Of UI38 §6's standard families (storage, files, clipboard, URLs, notifications, time,
lifecycle, preferences, accessibility) only **files.open/files.save** exist as host-handled
kinds (grep of templates: clipboard 0, timer 0, notification 0, lifecycle 0). Timers and
clock, clipboard, URLs and notifications are unimplemented; apps that need time read it
directly. Effect payloads are stringly JSON, hand-built per app (`json!({"accept": [...],
"suggestedName": ...})` at visicalc:274/286, photo-picker:118, spice:1106/1119) and hand-parsed
(base64 decode of `{"bytes"}` in engram, photo-picker:164, visicalc, spice, journal). There is
no typed Rust crate for UI87 file-effect requests/results.

### 1.3 Conformance: what `mosaic-app-conformance` proves and what it does not

`mosaic-app-conformance` is a **fixture app** (a counter: `increment`, `requestEffect`,
notify effect, `failEnvironment` switch, `awaitedEffects` prop) exported through both the C ABI
(`lib.rs:257`) and wasm (`lib.rs:675`), plus 8 Rust tests:
`awaited_results_are_atomic_and_checkpoint_only_when_settled`,
`native_completion_symbol_returns_owned_diagnostics_and_updates`,
`an_await_a_host_never_completes_is_reported_in_props`,
`a_cancelled_or_failed_effect_stops_being_outstanding`,
`a_notify_effect_is_not_reported_as_awaited`, `starts_dispatches_snapshots_and_restores`,
`fail_environment_switches_...`, `rejects_unknown_events_without_advancing_revision`.

The *host* side is proven by separately hand-written programs per host that load this
fixture library:

| Host | Binding conformance program | checks (grep assert-ish) | Effect driver | cancel covered | CI |
|---|---|---|---|---|---|
| Qt | conformance/qt/main.cpp (140) | 39 | tests/qt_effect_driver/main.cpp (666) | yes (7) | Linux `mosaic-linux-runtime`, offscreen; effect test skip-as-pass without Qt6 |
| SwiftUI | conformance/swiftui (Program.swift 107 + PlatformEffectsChecks 701) | 28 | tests/swift_effect_driver/main.swift (357) | **no** | macOS step in `build` job (ci.yml:6105+) |
| Compose | conformance/compose (Conformance.kt 206, MosaicPlatformEffectsTest.kt 825) | 57 | tests/compose_effect_driver/Driver.kt (412) | **no** | Linux JVM; effect test skip-as-pass without kotlinc |
| Flutter | conformance/flutter (296) + flutter-platform-effects (1,852) | 70 | tests/flutter_effect_driver/driver.dart (442) | **no** | Linux + mac/win/arm matrix (`mosaic-flutter-platform-library`, MOSAIC_REQUIRE_DART) |
| XAML | conformance/xaml (221) + xaml-platform-effects (628) | 73 | tests/xaml_effect_driver/Driver.cs (889) | **no** | Windows step in `build` (ci.yml:6681+); drivers also run on Linux dotnet |
| Web | mosaic-app-wasm/js/conformance.test.mjs (138), file-effects.test.mjs (362) | — | — | yes | only `visicalc.yml` |

**Covered** (somewhere): lifecycle create/dispatch/snapshot/restore/destroy, buffer ownership,
missing-prop startup failure, persistence restart and quarantine of corrupt state
(`MOSAIC_EXPECT_PERSISTENCE_WARNING`), environment report dedupe and refusal retry,
Await answered/failed/deferred/chained/unanswered-swept, Notify, close-while-pending (XAML
heavy), UTC offset, file-name rules per host.

**Not covered / gaps**:

- No shared scenario file; each host's steps are re-typed, so coverage drifts (cancel above;
  `failEnvironment` absent from Qt and SwiftUI conformance programs).
- No host test drives a Rust panic (`MOSAIC_STATUS_PANIC=6`) or `POISONED=7` through a real
  binding; no host test of `ENCODE_ERROR`, `DECODE_ERROR` from the host's own malformed
  envelope, sequence gap, or protocol mismatch at the binding level.
- No test of a hostile Update coming *from* the library (huge props, deep JSON, non-UTF-8
  diagnostic, effect id > 2^53) against each host's decoder.
- No concurrency test (two threads on one handle), no test of completion after destroy
  through a binding (UI47 §8.2 "old-instance completions never reach app code" is tested in
  Rust/JS only).
- UI47 §5.5.4 known limit: startup effects are fail-swept because handlers install after
  construction; documented, not tested as a negative control per host.
- Persistence I/O faults (disk full, EACCES, rename failure, partial write) cannot be injected:
  hosts call File APIs directly (§9).
- Visible native-UI workflow conformance exists only per app (task/journal/engram UI tests),
  not as a host-generic suite.

---

## 2. Package-by-package findings

### 2.1 mosaic-app-runtime

- Contract: UI38 §4, UI47 §5/§8, UI48. Code matches the spec'd types; additions
  (`complete_effect`, `environment_changed`, `Delivery`, `EffectResult`, `MAX_EFFECT_ID`,
  environment axes) are specced in UI47/UI48. Divergence: UI38 §4 says props/events are
  validated against the package contract — not done here (finding 7). UI38 §4.1 "Unknown
  events are protocol errors" — runtime cannot know names; apps return app errors.
- Size: 1,487 LOC, one file (≈850 prod). Cohesive. Public surface is larger than it needs to be
  (`Environment` vocabulary, 9 enums, `RuntimeError` with 16 variants all in one module).
  Candidate split: `wire` types / `protocol` state machine / `environment`.
- Deps: serde, serde_json only. Leaf.
- Evidence: 21 unit tests (state machine, wire round trip, effect id rules, environment
  successor chain at `lib.rs:1088-1140` — a small hand-rolled exhaustive walk). No property
  tests (the sequence/revision/pending-set state machine is an ideal model-based PBT target),
  no fuzz of `Event`/`StartContext`/`EffectResult` decode, no benchmark, no warrant.
- Capabilities: manifest `capabilities: []`; verified no host API (grep). Clean.
- Robustness: `expect("an environment always serializes")` at :330 (infallible in practice);
  `unreachable!()` in `restore` guarded by `settled()`. serde_json default recursion limit
  (128) bounds depth; no input size limit at this layer (delegated to bridges).
- Error model: typed `RuntimeError<E>`; good.

### 2.2 mosaic-app-capi

- Contract: UI38 §5 + UI47 §5.2; header `include/mosaic_app.h` (63 LOC) mirrors the Rust enum,
  tested by `c_header_tracks_the_rust_protocol_and_status_values`.
- Size: 751 LOC (≈510 prod). Fine.
- Unsafe: 22 `unsafe fn`/`unsafe extern "C"`, 5 `unsafe {}` blocks (all in tests), 7
  `# Safety` doc sections on public bridge fns, 0 `SAFETY:` comments; raw ops
  (`ptr::write`, `slice::from_raw_parts`, `Box::from_raw`, `Vec::from_raw_parts`) are not
  individually justified. Ownership: input copied (`read_input` → `to_vec`), output is a
  leaked `Vec` returned as {ptr,len,capacity} and reclaimed by `mosaic_buffer_free` — trusts
  caller-supplied `capacity` (UB if a host mutates it). Handle = `Box<CapiApp<A>>` as
  `void*`, no type tag/magic, so wrong-app or freed handle is UB. `destroy` drop is inside
  `catch_unwind`. No thread-safety statement in the header.
- Panics: `catch_unwind(AssertUnwindSafe(...))` around create and every operation; panic sets
  `CapiApp.poisoned`; diagnostics bounded to 16 KiB at a char boundary (tested). Good.
- Evidence: 7 tests; no Miri, no sanitizer, no fuzzing of the byte entry points (prime fuzz
  target: `mosaic_app_dispatch` with arbitrary bytes).
- Capabilities: `[]` with a justification for exports. Acceptable.

### 2.3 mosaic-app-wasm

- 219 LOC; `Bridge<A>` keyed by `u32` handle (never reused), `op`-tagged JSON request envelope
  (a wrapper around the same Event/Snapshot/EffectResult types), 64 MiB per `alloc`, unknown
  pointers ignored (no host-supplied address is dereferenced — good design).
- Gaps: 0 Rust tests (`cargo test` shows 0); total buffer memory unbounded; no panic
  containment (module traps; JS marks module failed); `thread_local` `RefCell` gives a trap on
  re-entrancy (journal relies on this, journal:1178). `environmentChanged` path goes through
  dispatch (consistent).
- JS loader `mosaic-host.mjs` (106) and `mosaic-file-effects.mjs` (369): file effects take an
  injected `environment = globalThis` (`createBrowserFileEffects(host, environment)`, :210) —
  a real seam, but it **defaults** to the ambient global (rule 17 says interfaces must not
  default to native backends).
- UI38 backlog still shows this as unimplemented.

### 2.4 mosaic-app-bindings

- Generator crate: `src/lib.rs` 2,484 LOC = `include_str!` templates + string `.replace`
  stamping (`bind_application`, :502, escapes `\\ " \n \r \t` only) + 46 tests that assert on
  template **text** (328 `.contains(` and 87 `.find(` calls). Text assertions prove presence of
  strings, not behaviour; the crate's own test header says so (tests/qt_effect_completion.rs
  lines 3-10).
- Templates (the real host runtimes), LOC: compose 2,499 (4 files), swiftui 2,698 (5),
  qt 2,197 (4), xaml 2,923 (2 — `MosaicRuntimeHost.cs` 1,837 is a god-file mixing loading,
  FFI, JSON, profiling, persistence, quarantine, settling, environment), flutter 3,739 (3 —
  `mosaic_platform_effects_core.dart` 1,924, `mosaic_host.dart` 1,651).
- 74 CHANGELOG.d shards; many are "every host" fixes (drift evidence).
- Capabilities manifest `[]` is true for the generator. The **templates** it emits use fs, env,
  ffi, time, ui — no manifest describes the generated hosts' authority.
- Global state: XAML host is a `public static class` with `private static Runtime? State =
  Load()` (:153) — implicit process-wide singleton loaded in a static initializer (rule 16);
  env-driven profiling sink (:22).
- Monkey-patch allowlist: `tests/swift_effect_driver/main.swift::SW1` (1),
  `tests/xaml_effect_driver/Driver.cs::CS1` (5).

### 2.5 mosaic-app-conformance

- 675 LOC, cdylib+rlib, deps capi + runtime + wasm. Exports both ABIs. 8 tests (above).
  2 `unsafe` in tests without SAFETY. Manifest `[]`, accurate.
- Design is good (an observable `awaitedEffects` prop turns a silent host bug into a visible
  failure), but it is a single counter fixture; it does not exercise large payloads, deep JSON,
  many effects, or panics.

### 2.6 mosaic-ios-project

- 1,375 LOC, zero dependencies, 16 tests, typed `ProjectError` (InvalidText/InvalidPath/
  DuplicatePath), deterministic ids. Pure; manifest `[]` accurate. Minor: `module_map(module,
  header)` (:156) interpolates without escaping (inputs come from the builder). God-function
  `project_pbxproj` spans ~700 lines (161-861).

### 2.7 mosaic-microbenchmark

- Benchmarks `mosaic-vm` tree walk, **not** the app runtime/C ABI/JSON envelopes (the real
  per-keystroke hot path: whole-state clone in task, whole-collection JSON in engram — §2.8).
- Library code reads `std::env::var("GIT_REVISION"/"GITHUB_SHA")` (lib.rs:285-286) and uses
  `std::fs::File` (:17); manifest declares fs read/write/create with target `"*"` — wildcard
  authority (rule 18) for a CLI that needs one named output file.

### 2.8 App crates

| Crate | Prod/total LOC (biggest file) | Tests | Caps manifest | Direct host API | Notes |
|---|---|---|---|---|---|
| task | 2,617 / 4,838 (lib.rs) | 56 | **missing** | `SystemTime::now` :288 (injectable via `with_clock(fn)`) | dispatch clones whole app per event for rollback (:2290); 71 string event arms; 4 silent `return Ok(self.update())` no-ops on bad index (e.g. `delete_task` :1872); 5 `expect`, 1 `unreachable!` (:557) |
| journal | ~1,500 / 2,953 | 66 | `[]` but reads clock | `SystemTime` :1150; wasm `extern "C" now_ms` :1162 (1 unsafe, has SAFETY) | own `journal.now_ms` wasm import convention |
| engram | 812 / 1,665 (+ tests/) | 31 + 3 | **missing** | `SystemTime::now` :273, no seam | thin adapter over stringly `engram-core-wasm` facade; full collection JSON reply per event (documented); 512 MiB base64 import cap (:90); `complete_effect` removes pending id before a fallible `self.update()?` (:600-628) → error path mutates state |
| visicalc | 1,164 | 17 | **missing** | none | 16 MiB file cap; 2 unsafe in tests, no SAFETY |
| photo-picker | 365 | 9 | **missing** | none | decodes whole base64 payload just to count bytes (:158-166), no cap |
| spice | 3,556 + 3,362 | 50 | `[]` | none | uses crates.io `base64 0.22` while siblings use in-repo `coding_adventures_base64` |

Common to all: rlib exports global `#[no_mangle]` ABI symbols; BUILD files for task, journal,
visicalc, spice omit `--locked`; no property tests, no fuzzing of `restore()` (which parses
host-persisted, i.e. untrusted, files), no dev-dependencies at all. Release-state gate
(mosaic-release-state-gate-v1) adopted by task (legacy fixture) and engram only; journal and
visicalc not yet; XAML upgrade half and Electron/web are explicit gaps; XAML recovery step is
`continue-on-error`. On-disk snapshot encodes `bytes` as a JSON integer array (3-4x size
blow-up for engram's tens-of-MB collections).

Deep sample — task-mosaic-app: adapter over `task-core`; state = `TaskAppState` serialized as
the snapshot; error model typed (`TaskAppError` 4 variants) but `Engine(String)` stringly;
rollback-by-clone is correct but O(state) per keystroke; `restore` validates schema/version and
`projects.is_empty()`, then `repair()`; indexing `tasks[&id]` relies on repaired invariants.
Deep sample — engram-mosaic-app: exemplary docs and the right capability shape for files
("the bytes travel, not the path" — host picks one file, app never sees a path, matching rule
18), careful memory work (`RawValue`, `snapshot_peak.rs` allocator test), but no clock seam and
no manifest; still coexists with the bespoke `engram-capi` (~40 `eg_*` symbols) and XAML/
Electron hand-written hosts.

### 2.9 Flux libraries

| Package | src LOC (biggest) | tests | platform/host use | notes |
|---|---|---|---|---|
| cpp/mosaic-flux-qt | Store.h 268 | 29 | `std::cerr` (Middleware.h:59); **no Qt include at all** | thread_local re-entry guard |
| csharp/Mosaic.Flux | Store.cs 188 | 29 | `Console.WriteLine`, `DateTime.UtcNow` (DevTools.cs:31-32, Middleware.cs:55,71) | no WinUI dependency |
| dart/mosaic-flux-flutter | store.dart 134 | 31 | `print`, `DateTime.now` (devtools.dart:17-19, middleware.dart:37,48); deps only `meta` | **no Flutter import** |
| kotlin/mosaic-flux-compose | Store.kt 128 | ~29 (L0 runner) | `println`, `System.err`, `Instant.now` (DevTools.kt:25-27, Middleware.kt:31,43); kotlinx.coroutines | **no Compose import** |
| swift/mosaic-flux-swiftui | Store.swift 195 | 26 | `print`, `Date()` (DevTools.swift:37,80; Middleware.swift:54); Foundation only | **no SwiftUI import** |
| ts/mosaic-flux-html | dom.ts 174 | 54 (jsdom) | DOM `Element/HTMLElement/Node` (dom.ts 12 hits), `window.postMessage(…,"*")`, `WebSocket("ws://localhost:9229")`, `console.*` | identical to webcomponent |
| ts/mosaic-flux-webcomponent | element.ts 202 | 75 (jsdom) | `extends HTMLElement`, `attachShadow`, `customElements` (element.ts 11 hits) + same as html | |
| ts/mosaic-flux-react | devtools.ts 216 | 48 (node:test) | `react` hooks (react.ts), `window.postMessage`, `WebSocket` | react.ts excluded from coverage |

All 8: README + CHANGELOG + BUILD present; no `required_capabilities.json`; no shared
vectors; devtools `WebSocketSink` queues unboundedly until open (devtools.ts ~:100) and targets
the Node inspector's default port 9229.

---

## 3. FFI and unsafe (extra question 2)

### 3.1 Counts

| Crate | unsafe sites | SAFETY comments | where |
|---|---|---|---|
| mosaic-app-capi | 22 unsafe fn/extern + 5 test blocks | 0 (7 `# Safety` docs) | bridge + macro |
| mosaic-app-conformance | 2 (tests) | 0 | lib.rs:381,388 |
| visicalc-mosaic-app | 2 (tests) | 0 | lib.rs:1113,1120 |
| journal-mosaic-app | 1 (wasm import call) | 1 | lib.rs:1180 |
| engram-mosaic-app | 7 (test GlobalAlloc) | 1 (covers impl) | tests/snapshot_peak.rs:41-61 |
| runtime, wasm, bindings(rs), ios, task, photo, spice | 0 | — | — |

Host-side FFI (not Rust): JNA (`compose/MosaicRuntimeHost.kt:84 interface MosaicNativeApi :
Library`), Dart FFI `DynamicLibrary.open` + `lookupFunction` (flutter/mosaic_host.dart:406,633),
.NET `NativeLibrary` (7 calls, xaml), `QLibrary::resolve` (qt), C loader with dlopen on macOS /
static link on iOS (swiftui/CMosaicRuntime.c). Flutter core also does raw FFI for descriptor
transfer (`_MosaicOpenNative`, `_MosaicTransferNative`, core.dart:1060-1065).

### 3.2 Ownership across the boundary

- C ABI: caller owns input; Rust copies it. Rust owns output until `mosaic_buffer_free`;
  header requires "released exactly once before its output slot is reused". Diagnostics are
  returned in the same buffer on failure. Handles owned by caller until `mosaic_app_destroy`.
- Wasm: host never passes addresses Rust dereferences; Rust keys buffers by its own pointer
  value; `call` consumes the input buffer; responses are length-prefixed and must be `free`d.
- JNI is not used (JNA instead). No objc/web-sys/js-sys/jni crates in any scope Cargo.toml.

### 3.3 Panics across FFI

- Native: contained (`catch_unwind`) and poisoning, tested in capi.
- Wasm: not contained; trap → module-wide failure (JS marks `failed`).
- Neither path is exercised from any host binding test.

---

## 4. Capabilities and authority (extra question 3)

- Rust runtime crates reach no host service (verified by grep: 0 hits for fs/env/process/
  time/stdout/net/thread in runtime, capi, wasm, bindings src, ios-project).
- App crates: file I/O always goes through `files.open`/`files.save` Await effects; the host
  shows a native picker and passes **bytes**, never a path or directory handle, so authority is
  one user-chosen file (rule 18 satisfied for user files). Clock is ambient (task, engram,
  journal). No app uses storage/clipboard/timer effects because they do not exist.
- Generated hosts (application boundary) hold broad ambient authority by design: env vars
  (`MOSAIC_APP_LIBRARY`, `MOSAIC_APP_STATE_PATH`, `MOSAIC_APP_DEBUG`, `MOSAIC_PROFILE_PATH`),
  per-user data directory read/write/rename for state + `.tmp` + `.corrupt[.1-.9]` siblings,
  dynamic library loading. No manifest declares this; the state-file write is directory-scoped
  (siblings), which is reasonable for atomic replace but undocumented as a grant.
- Picker defaults: hosts start Open dialogs in Pictures when only images are accepted
  (CHANGELOG 00360-00390) — UX, not authority.
- UI47's `[host_effects]` lets a package inject a handler per backend; handlers receive the
  whole host object (Qt `MosaicHost&`, Swift `MosaicRuntimeHost`) rather than an attenuated
  "answer effect kinds K" capability.

---

## 5. Platform (E6) tests per host (extra question 4)

All Mosaic native lanes live inline in `.github/workflows/ci.yml` (7,756 lines), gated by
`detect` path probes (`code/scripts/mosaic_{xaml_windows,swift,qt,flutter,compose}_runtime_ci_acceptance.py`).
They run only when a PR touches matching paths, plus schedule/full builds.

| Host | Real-platform evidence in CI | Where | Local-only / gaps |
|---|---|---|---|
| Qt (Linux) | build+install generated app, offscreen launch, runtime conformance, TaskApp QML UI test with restart (`task-mosaic-app/conformance/qt/ui-main.cpp`), Journal, Engram | ci.yml `mosaic-linux-runtime` (2946-4477) | effect driver test skip-as-pass if Qt missing in `build` |
| Flutter | Linux build + `flutter test` (TaskApp lifecycle, replace dialog, Engram scroll), platform library on macOS/Windows/arm64 | ci.yml 3484-3731, 2421 | `journal-mosaic-app/conformance/flutter/journal_scroll_test.dart` referenced nowhere in workflows (0 refs) |
| Compose desktop | Compose UI tests `TaskAppUiTest`, `JournalUiTest`, `JournalScrollUiTest` | ci.yml 3797-3916 | `*Screenshots.kt` have 0 file refs (local only) |
| Android | emulator launch gate + instrumentation `TrestleAndroidUiTest`, `JournalAndroidUiTest` (+Engram launch) | ci.yml 4394-4432 | |
| SwiftUI macOS | bundled conformance, TaskApp launch, platform-effects run | ci.yml 6105-6270 | `task-mosaic-app/conformance/swiftui/Sources/.../Program.swift` 0 direct refs (dir is copied) |
| iOS/iPadOS | XCUITest on iPad simulator for Trestle, Journal, Engram | ci.yml 6369-6597 | |
| XAML Windows | WinUI compile, startup smoke + UIA smoke (`taskapp-xaml-smoke.ps1`, no interactive desktop), .NET binding conformance, platform-effects | ci.yml 6681-7069 | UI38 still lists interactive-worker gate open; release XAML recovery `continue-on-error` |
| Web/wasm | node tests for loader + file effects | visicalc.yml:95-96 only | not run for other apps' wasm builds except journal/spice BUILD (`node --test js/wasm.test.mjs`) |
| Flux libs | unit tests only (jsdom for html/webcomponent) | per-package BUILD | none on a real platform; not needed if wrapped |

---

## 6. Monkey patching and global state

- Allowlisted (CI-S16 ratchet): swift_effect_driver SW1×1, xaml_effect_driver CS1×5,
  flux-html devtools JS2×1 + middleware JS3×10, flux-webcomponent devtools JS2×1,
  element JS3×1, middleware JS3×10.
- Global mutable state: XAML static host singleton; flux C++ `thread_local` re-entry flag;
  wasm `thread_local` bridge (one per module — acceptable at that boundary).

---

## 7. Error model

- Runtime/capi/wasm: typed and positioned by protocol stage; good.
- Apps: typed enums with `String` payloads (task `Engine(String)`, engram stringly facade
  replies). Silent no-ops: task out-of-range indices (4 sites) return the unchanged view as
  success — the exact class UI47 §4.2 warns about. Engram converts import merge errors into a
  status message (intentional, user-facing).
- Hosts: fail-sweep converts "no handler" into a failed completion (explicit, good);
  XAML `EffectHandler` setter silently assigns nothing when the library is absent (UI47 §5.5.4
  documents, mitigated by refusing stub shells).

---

## 8. Docs hygiene

All 21 packages have README, CHANGELOG(.d) and BUILD (verified). BUILD_windows exists for
ios-project, microbenchmark, journal, spice, kotlin flux, flux-react. Literate style is strong
in Rust crates and templates (long rationale comments). Specs: UI38 §11 markdown checkbox
backlog (rule 9) and stale statements listed in finding 9; UI33 "Canonical" conflicts with UI38
"supersedes".

---

## 9. Direct platform dependencies (owner's requirement)

Goal: no Mosaic block depends directly on DOM or any native toolkit; each sits behind a thin
injected wrapper so it can run against a simulated host with hostile inputs and fault plans
(VER00 §6).

### 9.1 Measured direct platform use

**Rust runtime and app crates — platform-free.** No `web-sys`, `js-sys`, `jni`, `objc`,
`windows`, `cairo` in any Cargo.toml in scope. Only ambient services: clock (task :288,
engram :273, journal :1150) and journal's raw wasm import (`#[link(wasm_import_module =
"journal")] fn now_ms()` :1160-1164). microbenchmark: fs/env (§2.7).

**Flux libraries** (counts = lines matching platform/host API per file):

| File | Count | Examples |
|---|---|---|
| ts/mosaic-flux-html/src/dom.ts | 12 | `bindText(el: Element…)` :28, `applyStyle(el: HTMLElement…)` :102, `container.firstChild`/`nextSibling` :143,162 |
| ts/mosaic-flux-html/src/devtools.ts | 10 | `window.postMessage(…, "*")` :70, `new WebSocket("ws://localhost:9229")` :62, `Date.now()` :40 |
| ts/mosaic-flux-html/src/middleware.ts | 6 | `console.error` :32, `console.groupCollapsed` :46 |
| ts/mosaic-flux-webcomponent/src/element.ts | 11 | `class MosaicHostElement extends HTMLElement` :56, `attachShadow` :100, `customElements.define/get` :183-188 |
| ts/mosaic-flux-webcomponent/src/{dom,devtools,middleware}.ts | 12/10/6 | byte-identical copies of the html files |
| ts/mosaic-flux-react/src/devtools.ts | 18 | `window.postMessage(message, "*")` :121, WebSocket :124 |
| ts/mosaic-flux-react/src/react.ts | 1 import block | React hooks import :22-29 |
| swift/mosaic-flux-swiftui | 3 | Foundation only; `print` DevTools.swift:80, Middleware.swift:54; `Date()` :37 |
| kotlin/mosaic-flux-compose | 4 | `println`, `System.err.println` Middleware.kt:31; `Instant.now()` DevTools.kt:25 |
| dart/mosaic-flux-flutter | 4 | `print` middleware.dart:37,48; `DateTime.now()` devtools.dart:17 |
| csharp/Mosaic.Flux | 4 | `Console.WriteLine` Middleware.cs:71, DevTools.cs:32; `DateTime.UtcNow` :31 |
| cpp/mosaic-flux-qt | 1 | `std::cerr` Middleware.h:59 |

Despite their names, the five native flux ports do **not** import SwiftUI, Compose, Flutter,
WinUI or Qt — only stdout/stderr and clocks. Only the three TS ports touch the DOM/React.

**Generated host templates** (the actual platform layer; counts of direct platform/host API
lines per file using per-language patterns — dialogs, FS, env, dynamic loading, time zone,
UI-thread dispatch):

| Template | LOC | direct API lines | Examples |
|---|---|---|---|
| swiftui/MosaicRuntimeHost.swift | 967 | 16 | imports AppKit+UIKit+CMosaicRuntime; `ProcessInfo…environment["MOSAIC_APP_LIBRARY"]` :153 |
| swiftui/MosaicPlatformEffects.swift | 1,310 | 17 | NSOpenPanel/NSSavePanel (macOS), UIDocumentPickerViewController (iOS) :23-24 |
| compose/MosaicRuntimeHost.kt | 1,041 | 34 | JNA `Native`, `System.getenv("MOSAIC_APP_STATE_PATH")` :832, `LOCALAPPDATA` :844, `java.nio.file.Files` |
| compose/MosaicPlatformEffects.kt | 190 | 24 | `java.awt.FileDialog(null as Frame?, "Open", LOAD)` :44, `SwingUtilities` |
| compose/android/MosaicPlatformEffects.kt | 336 | 20 | `ContentResolver`, `Intent` :65, `Handler/Looper`, androidx.activity |
| compose/MosaicFileEffects.kt | 932 | 2 | java.io/java.util only — already platform-neutral |
| flutter/mosaic_host.dart | 1,651 | 30 | `dart:ffi`, `DynamicLibrary.open(requested)` :633, `Platform.environment` :631, `dart:io` File |
| flutter/mosaic_platform_effects.dart | 164 | 7 | `package:flutter/material.dart`, `file_selector` `openFile` :45, `getSaveLocation` :54 |
| flutter/mosaic_platform_effects_core.dart | 1,924 | 36 | `dart:io`, `dart:isolate`, raw FFI descriptor transfer :1060-1065 (no Flutter import) |
| xaml/MosaicRuntimeHost.cs | 1,837 | 32 | `NativeLibrary`, `Environment.GetEnvironmentVariable("MOSAIC_PROFILE_PATH")` :22, static singleton :153 |
| xaml/MosaicPlatformEffects.cs | 1,086 | 23 | `FileStream` :528,703, `System.IO` |
| qt/MosaicHost.cpp | 1,155 | 30 | `QLibrary`, `qEnvironmentVariable` :55,1149, `QSaveFile`, `QStandardPaths` |
| qt/MosaicPlatformEffects.cpp | 669 | 29 | `QFileDialog::getOpenFileName` :304, `getSaveFileName` :310, POSIX `open/fcntl` |
| wasm/js/mosaic-file-effects.mjs | 369 | 4 | via injected `environment`: `showSaveFilePicker` :247, `document.createElement('a')` :284 |
| wasm/js/mosaic-host.mjs | 106 | 5 | `WebAssembly.*`, `new Date().getTimezoneOffset()` :14 |

(Generated *views* — QML, SwiftUI views, Compose UI, Flutter widgets, WinUI XAML, DOM — are
emitted by `mosaic-emit-*`, outside this scope; they are 100% direct platform code by nature.)

### 9.2 Seams that already exist

| Seam | Where | Fakeable today? | Used by tests? |
|---|---|---|---|
| `MosaicApp` trait | runtime :67 | yes (any Rust struct) | yes: runtime/capi/conformance test apps |
| C ABI itself | capi header | yes — swap the library | yes: the conformance cdylib is the "simulated app" for every host |
| `MosaicNativeApi : Library` (JNA) | compose/MosaicRuntimeHost.kt:84 | yes (Kotlin interface) | not by an in-language fake; real lib |
| `MosaicFileDialogs` | compose PlatformEffects.kt:33, swiftui :97, flutter core :122, xaml `IMosaicFileDialogs` :94, qt `class MosaicFileDialogs` (virtual) PlatformEffects.h:46 | yes on all five | yes: platform-effects conformance programs drive scripted dialogs |
| `MosaicDocumentPicker` / `MosaicOpenedDocument` / `MosaicSaveTarget` | compose FileEffects.kt:447-477, swiftui :443-475 | yes | yes (Android/iOS picker paths; iOS UI-test picker `MOSAIC_UI_TEST_PICKER`) |
| `MosaicPlatformEffectHost` | compose RuntimeHost.kt:125, swiftui :87, flutter core :166, xaml `IMosaicPlatformEffectHost` :106 | yes | yes (effect drivers) |
| Qt `EffectHandler = std::function<…>` | qt/MosaicHost.h:119 | yes | yes (qt_effect_driver) |
| `MosaicReplaceQuestion` (Flutter) | flutter core :134 | yes | yes (replace_dialog_test.dart) |
| Browser `environment` param | file-effects.mjs:210; `createMosaicModule(instance)` mosaic-host.mjs:26 | yes (defaults to globalThis) | yes (file-effects.test.mjs) |
| task `with_clock(fn)` | task lib.rs:322 | yes | yes (task tests) |
| Runtime library path, state path | env vars `MOSAIC_APP_LIBRARY`, `MOSAIC_APP_STATE_PATH` | only by process env (rule 20 flags env mutation) | yes — every CI harness |
| Flux `Middleware` | all flux ports | yes (logging can be replaced) | yes, but TS tests spy on `console` (allowlisted monkey patching) |

**Missing seams**: persistence/storage (every host writes files directly), library loading
(except Compose/JNA), UTC offset/locale/time zone, UI-thread dispatch (XAML has
`Func<Action,bool> runOnUi` :819 — the only one), environment observation (size class,
pointer — read from the toolkit inline), clocks in apps (engram/journal), flux devtools sinks
(hard-wired postMessage/WebSocket/console), DOM binding in flux-html/webcomponent
(functions take raw `Element`).

### 9.3 Hostile-input and fault injection today

| Point | Injectable now? | How | Gap |
|---|---|---|---|
| App → host Update (props/effects) | partially | write a hostile fixture cdylib | no such fixture; conformance app is benign (no huge/deep props, no id ≥ 2^53, no panic event) |
| Host → app events | yes in Rust | `MosaicRuntime` tests | no fuzzing; per-host malformed envelopes untested |
| Rust panic / poison | Rust only | capi test app `"panic"` | never through any host binding |
| Effect outcomes (ok/cancel/fail/never) | yes | scripted `MosaicFileDialogs` / handler | cancel only tested in Qt driver |
| Corrupt state file | yes | write bytes to `MOSAIC_APP_STATE_PATH` | via process env only |
| Disk full, EACCES, rename/fsync failure, partial write, slow FS | **no** | — | hosts call QSaveFile/FileStream/Files/File directly |
| Picked-file content (huge, empty, non-UTF-8, symlink, device name) | partially | name-rule tests per host; JS `MAX_FILE_BYTES` | sizes tested inconsistently; no shared corpus |
| Clock skew/backwards/NaN | journal wasm only (`clamp_host_ms`) | — | task via `with_clock`; engram none |
| Environment storms (rapid size changes, invalid axes) | yes | `failEnvironment`, dedupe tests | not in Qt/SwiftUI conformance programs |
| Library missing / wrong symbols / wrong ABI version | yes | env var to bad path (startup-failure smoke) | no ABI-version handshake beyond protocolVersion |
| DOM hostile content (flux-html) | no | — | binds raw elements; jsdom only |

### 9.4 Proposed minimal wrapper interfaces (operations Mosaic actually uses)

Design rule: each wrapper is a small interface owned by Mosaic, implemented once per platform
by a thin adapter (the only code allowed to import the toolkit), and once by a **simulated
host** (`mosaic-sim-host`) that supports scripted responses, recorded calls and a fault plan.
The host *logic* (sequencing, sweep, quarantine naming, name rules) moves into code that only
sees these interfaces — ideally once, in Rust, exported through the same C ABI (see §10).

1. **RuntimeLibrary** (all hosts): `load(bundledLocation) -> Result<Abi>`; `Abi.create(bytes)`,
   `dispatch(h, bytes)`, `completeEffect(h, id, result)`, `snapshot(h)`, `restore(h, bytes)`,
   `destroy(h)`, `bufferFree(buf)`. Sim: in-process fake app with fault plan (status codes,
   panic, oversized/deep/invalid UTF-8 output, slow returns). Removes `MOSAIC_APP_LIBRARY`
   from production (only the test adapter accepts a path).
2. **StateStore** (persistence): `read() -> Bytes | NotFound | Error`, `writeAtomically(bytes)`,
   `quarantine(reason) -> QuarantineName | AllNamesTaken`, `exists()`. Scope = one state file
   + its sibling names (rule 18). Sim: in-memory with faults (ENOSPC, EACCES, torn write,
   rename failure, symlink present).
3. **FileDialogs / DocumentPicker** (already exists on 5 hosts — standardise one shape):
   `chooseOpen(acceptMimes, startHint) -> Document | Cancelled | Error`;
   `chooseSave(suggestedName, mime) -> SaveTarget | Cancelled | Error`;
   `Document.read(maxBytes) -> Bytes`; `SaveTarget.write(bytes)`; `confirmReplace(name) -> bool`.
4. **Clock / TimeZone**: `nowMillis()`, `utcOffsetMinutes()`, `locale()`; plus the UI38 `time`
   effect for apps (`time.now`, `timer.once`, `timer.repeat`, `timer.cancel`) so Rust apps
   never read `SystemTime`.
5. **UiThread / Scheduler**: `post(action) -> bool`, `isUiThread()`, `after(ms, action)`.
   Sim: deterministic virtual-time queue (enables re-entrancy, close-during-callback and
   ordering tests now done ad hoc per host).
6. **EnvironmentProbe** (UI48): `current() -> {sizeClass, orientation, pointer, hover,
   colorScheme, reducedMotion, textScale}`, `onChange(callback)`. Sim: scripted change storms
   and invalid values.
7. **Announcer** (a11y): `announce(message, politeness)`.
8. **Diagnostics sink** (replaces `qDebug`, `print`, `Console`, `console`, flux devtools):
   `log(level, event)`; devtools transport `publish(event)` injected, no default WebSocket.
9. **Web: DomPort** (for flux-html/webcomponent and the HTML/web-component emitters):
   `createElement(tag)`, `setText(node, s)`, `setAttr(node, k, v|null)`, `toggleClass`,
   `setStyle(node, prop, v|null)`, `insertBefore(parent, node, ref)`, `remove(node)`,
   `firstChild/nextSibling`, `listen(node, type, handler) -> unlisten`,
   `defineElement(name, ctor)`, `attachShadow(host)`. Sim: an in-memory node tree that can
   inject hostile strings, throwing listeners, detached nodes.
10. **Web: BrowserFiles** (already `environment`): `showOpenFilePicker`, `showSaveFilePicker`,
    `download(blob, name)`, `readFile(file, maxBytes)` — remove the `globalThis` default.

Per platform the adapter is the only file importing: AppKit/UIKit (Swift), java.awt/Swing and
android.*/androidx (Kotlin), package:flutter + file_selector (Dart), Microsoft.UI.Xaml /
Windows.* / NativeLibrary (C#), QtWidgets/QtQuick/QLibrary (C++), DOM (TS).

---

## 10. Proposed decomposition into building blocks (leaf first)

Each block: own crate/package, own contract doc, own manifest, own evidence. Verify in this
order; a block is "verified" only when its listed evidence exists and runs fail-closed.

| # | Block | Contract it carries | Evidence to require |
|---|---|---|---|
| B1 | `mosaic-wire` (Rust) | Event/StartContext/Update/Effect/EffectResult/Snapshot JSON schema, versioned, plus JSON Schema file | golden vectors (shared JSON corpus), decode fuzz, size/depth limits, round-trip PBT |
| B2 | `mosaic-protocol` (Rust) — today's `MosaicRuntime` | sequence/revision/pending/poison state machine (UI38 §4.1, UI47 §8) | model-based PBT against a reference model; exhaustive small-state checks; 100% branch |
| B3 | `mosaic-contract` (Rust) | validate props/events against the package's exported root contract (generated from MIL) — moves the check out of 8 emitters | per-package golden contracts; negative vectors |
| B4 | `mosaic-effects-std` (Rust) | typed request/response for each standard kind (`files.open/save`, `time.*`, `timer.*`, `storage.*`, `clipboard.*`, `url.open`), file-name policy (device names, executable extensions, plain-name rule) **once** | shared vector corpus consumed by every host adapter; fuzz of name policy |
| B5 | `mosaic-abi-c` (today capi) | C ABI, ownership, poisoning, thread affinity, handle tagging | Miri on the bridge, ASan run from a C harness, fuzz `dispatch` bytes, `SAFETY:` on each op, deny `unsafe_op_in_unsafe_fn` |
| B6 | `mosaic-abi-wasm` | same envelope, panic containment equivalent (catch_unwind where possible or documented module poison), total memory budget | Rust unit tests, shared vectors, JS run in main CI |
| B7 | `mosaic-host-core` (Rust, new) | the host state machine now copied 6×: envelope sequencing, effect routing/defer/fail-sweep, settle, persistence policy (when to snapshot, atomic write protocol, quarantine naming), environment dedupe/hold-back — written against interfaces 1-8 of §9.4 and exported through the C ABI so each language host becomes a thin adapter | runs entirely on `mosaic-sim-host` with fault plans; this replaces most per-host harness code |
| B8 | `mosaic-sim-host` | simulated platform for interfaces §9.4 with scripted responses, recorded calls, fault plans (VER00 §6) | its own tests + negative controls (a deliberately broken host must fail) |
| B9 | Platform adapters ×6 (Swift macOS/iOS, Kotlin desktop/Android, Dart, C#, C++/Qt, TS/DOM) | implement §9.4 interfaces only; no policy | one **shared, data-driven** conformance scenario file executed by every adapter; E6 smoke per platform; fail-closed (`MOSAIC_REQUIRE_*`) |
| B10 | App cores (`task-core`-style, per app) | pure domain + `MosaicApp` impl, no `#[no_mangle]`, clock/time via effects, manifest | unit + PBT + `restore` fuzz + release-state fixture |
| B11 | App ABI shells (`<app>-mosaic-cdylib`) | one line: `export_mosaic_app!` + `export_mosaic_wasm!` | symbol-set check |
| B12 | Products (generated app + package) | UI38 §10 workflow | E6 UI tests per host (already strong for task/journal/engram) |

Flux libraries: decide explicitly — either retire them (UI38 supersedes; only
`visicalc-compose` consumes the Kotlin one) or recast as one Rust-defined store contract with
shared vectors and per-language thin ports. In either case merge `mosaic-flux-html` and
`mosaic-flux-webcomponent`'s duplicated core and route console/DOM/devtools through
injected ports.

Verification order: B1 → B2 → B4(policy part) → B5 → B6 → B8 → B7 → B3 → B9 (one host first,
Qt or Compose, then the rest against the same scenario file) → B10 → B11 → B12.

---

## 11. Distinguishing verified-absent from not checked

Verified absent (searched): `.warrant` files in scope; fuzz targets; proptest/quickcheck;
dev-dependencies in scope crates; Miri/sanitizer jobs for mosaic crates; JSON conformance
vectors under bindings `conformance/` and `tests/`; host-binding tests of panic/poison;
clipboard/timer/notification/lifecycle effect kinds in templates; required_capabilities.json
in task/engram/visicalc/photo-picker and all 8 flux packages.

Not checked: whether `build` job Linux runners have Qt6/kotlinc so the skip-as-pass tests
actually execute in CI; line-level review of each template beyond the greps quoted; spice and
visicalc internals beyond effects/limits; UI48 §7 per-host details; Kotlin flux exact test
count (L0 `register*` functions, ~29 estimated from function counts).
