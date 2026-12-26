# UI96 — Fake platforms: every Mosaic backend behind host ports, simulated on Linux

**Status:** Draft for owner review, 2026-12-26. Specification only: no code
lands with it. The decisions in §15 are open.
**Number:** UI94 and UI95 are taken by open pull requests (#22806 "UI94
readable Mosaic", #22892 "UI95 Mosaic component warrants"), so this is UI96. If
another spec claims UI96 first, renumber this one.
**Builds on:** [UI92](UI92-mosaic-verified-building-blocks.md) (rules R2, R3,
R7 and R9; §7, the platform wrappers; finding 11),
[BR04](BR04-repo-owned-dom.md) (`DomPort`, the one port that exists),
[VER00](VER00-verified-shipping-program.md) §6 (the simulated host) and §8.6.4
(libraries take capabilities as arguments),
[VER27](VER27-layered-validation-roadmap.md) §4.13 (each layer verified on its
own), [VER38](VER38-host-capabilities-as-warrant-contracts.md) (host ports
declared in Warrant), [UI38](UI38-mosaic-native-application-runtime.md) (the
runtime and its effects), [UI48](UI48-host-environment.md) (the environment
vocabulary), [UI89](UI89-mobile-targets.md) (phones),
[UI32](UI32-cross-backend-project-shells.md),
[UI87](UI87-standard-file-effects.md), [UI90](UI90-mosstyle-platform-neutral.md).
**Extends:** UI92 §7. UI92 says that ports and simulated implementations must
exist. This spec says what they are for each platform, how the fakes are kept
honest, how their value is measured, and in what order to build them. It also
adds GPUI as a tenth backend, built on the ports from its first line.
**Evidence:** read from `origin/main` at `bcfd994edda` on 2026-12-26. Nothing
was built or run for this spec. Line numbers are from that commit. Facts about
GPUI come from the crates.io registry on the same day (§8.2).

---

## 1. The request

The owner, 2026-12-26, in three messages, verbatim:

> One thing I would love to do is figure out if we can write fake Android, fake
> iOS, fake Windows, fake Mac, fake QT and others so that we can unit test these
> generated outputs rather than launching them to test for real. We will also do
> that. But we should be able to simulate the presence of iOS on a linux machine
> for example to catch most bugs or something like that. This goes back to not
> relying at all on any of the native APIs directly. instead, put them behind
> wrapper interfaces and allow you to talk through composition

> We will definitely run it against real devices. The idea is to catch 80+% of
> the bugs before something reaches a real device

> And make sure you are adding GPUI as a backend as well

So there are three goals.

| # | Goal | Where |
|---|---|---|
| G1 | **Fakes as a filter.** Generated output is unit tested against fake platforms on Linux. The fakes sit in front of real devices and should catch 80% or more of bugs before anything reaches one. | §5, §9 |
| G2 | **Real devices are required.** Device and emulator runs are part of the plan, with a cadence. They are not optional and not a fallback. | §5.4, §11.4 |
| G3 | **No native API called directly.** Every platform sits behind a wrapper interface reached by composition. GPUI joins as a backend built that way from the start. | §4, §6–§8 |

Four things have to be said plainly at the start.

1. **A fake iOS is not iOS.** SwiftUI, UIKit, AppKit, WinUI and the Android
   framework do not exist on Linux, and this spec does not rebuild them. What
   can be faked is the part of each platform that Mosaic *uses*, which §3
   measures. The rest stays hidden behind an adapter that only the real
   platform can test.
2. **A fake that nobody checks against the real thing drifts.** So the fakes
   and the real hosts run the same test vectors, and the comparison is itself
   a check (§9).
3. **"80%" is a number, so it needs a measurement.** §10 defines it, proposes
   how every miss is recorded, and gives a first estimate from the repository's
   own bug history. The estimate is rough and §10.3 says why.
4. **Most of this cannot start from today's generated code.** Today's views
   call the toolkit directly (§3.1). The fakes arrive as each backend moves
   behind its ports, one brick at a time (§14).

## 2. Words used here

| Word | Meaning |
|---|---|
| **Port** | A small interface that Mosaic owns. Mosaic code calls a port and never a platform API. |
| **Adapter** | The real implementation of a port for one platform. The only code allowed to import the toolkit or the OS API. |
| **Fake** | An in-memory implementation of a port, for tests. It records calls and replays a fault plan. |
| **Kit** | The port for views: one operation per kernel primitive (UI92 §7.3). |
| **Host ports** | The ports for everything else: storage, files, clock, threads, lifecycle and so on. |
| **Profile** | A data table describing how one platform behaves: its back button, safe areas, lifecycle and the rest (§5.2). |
| **Vector** | One shared test case: a fixture, a list of steps, and the expected result (§9). |
| **Composition root** | The one place in an application that builds adapters and hands them to the rest: the generated `main`, `Activity` or `App`. |
| **Tier A, B, C** | The three places a vector can run: a Rust simulator, a fake in the target language on Linux, a real device or emulator (§5). |
| **Escape** | A bug first seen in tier C, or by a user, that tiers A and B did not catch (§10). |

## 3. What the code calls today

This section is the evidence. It covers the generated views (from the nine
emitters), the hand-written host templates, and the project shells. GPUI has no
emitter yet, so its rows describe the API it *would* call; §8 treats it fully.

Paths are shortened:

| Short | Full path |
|---|---|
| `E/<name>` | `code/packages/rust/mosaic-emit-<name>/src/pipeline.rs` |
| `T/<dir>/<file>` | `code/packages/rust/mosaic-app-bindings/templates/<dir>/<file>` |
| `AB` | `code/packages/rust/mosaic-package-artifact-builder/src/lib.rs` (the project shells live here) |
| `A2`, `A3` | the audit reports in [`data/ui92-audit/`](data/ui92-audit/) |

An emitter line is the Rust line that *prints* the platform call into generated
code. The samples are one per kind of call, not a full list. A2 §9.1 has the
counts: for example 148 `Row`, 101 `semantics` and 67 `Box` in the Compose
templates, and up to 60 `import androidx.compose.*` lines per generated file.

**GPUI rows are not read from code in this repository.** They name GPUI's
public API as its documentation describes it. They were not checked against
the 0.3.0 source for this spec. Brick G1 (§14) checks every name before any
code depends on it.

### 3.1 The headline

| Layer | Direct platform use today | Seam that already exists |
|---|---|---|
| Generated views | Total. Every view is written against the toolkit. | Only the event boundary: props in, `dispatch(event)` out (A2 §9.1). |
| Host templates | 2,200–3,700 lines per platform, written by hand six times (UI92 finding 11). | File dialogs and the effect host are interfaces on five hosts (A3 §9.2). |
| Project shells | Direct: `Activity`, `WindowGroup`, `QQuickView`, `runApp`. | None. |
| Rust runtime and app cores | None: no `web-sys`, `jni`, `objc` or `windows` crate (A3 §9.1). | The `MosaicApp` trait and the C ABI. |
| Paint backend | None. Its output is a `PaintScene` value (`mosaic-emit-paint/src/lib.rs:81`, `:1006`). | It is already headless. |
| GPUI backend | Nothing exists. | It is designed with every seam in place (§8). |

Only `DomPort` exists as a port with fakes
(`code/packages/typescript/dom-port/src/port.ts`, `recording.ts`, `hostile.ts`).

### 3.2 View construction and layout

| Backend | What generated code calls | Where |
|---|---|---|
| SwiftUI (iOS, iPadOS, macOS) | `import Combine`, `Foundation`, `SwiftUI`, then `AppKit` or `UIKit`; `VStack`, `ScrollView`, `GeometryReader`, `.frame`, `Picker`, `Slider`, `Image(systemName:)` | `E/swiftui:572`, `:1065`, `:4612`, `:678`, `:687`, `:5632`, `:1485`, `:4664` |
| Compose (Android, desktop) | `import androidx.compose.*`; `Box(`, `Column(`, `Row(`, `Popup(`, `verticalScroll` | `E/compose:274`, `:1108`, `:8565`, `:8778`, `:8547`, `:409` |
| Flutter | `Column(children:)`, `LayoutBuilder(`, `SingleChildScrollView(`, `SafeArea(` | `E/flutter:3993`, `:8079`, `:8159`, `:8095` |
| Qt | `import QtQuick`; `RowLayout {`, `Repeater {`, `Popup {`, `TapHandler {` | `E/qt:4502`, `:9665`, `:9778`, `:7715`, `:9421` |
| WinUI XAML | `<Grid>`, `<StackPanel>`, `<TextBlock>`, `<ScrollViewer>`, `ItemsRepeater`, `{x:Bind}` | `E/xaml:3966`, `:4307`, `:5440`, `:14080`, `:5929`, `:1964` |
| React | JSX DOM elements, `useRef`, `useEffect`, `dialog.showModal` | `E/react:469`, `:687`, `:3233` |
| Web component | `class … extends HTMLElement`, `attachShadow`, `shadowRoot.innerHTML = …`, `customElements.define` | `E/webcomponent:855`, `:878`, `:1065`, `:931` |
| HTML | `root.innerHTML = renderTemplate(…)`, `querySelectorAll`, a delegated `click` listener | `E/html:1147`, `:838`, `:717` |
| Paint | none; builds `PaintInstruction` values | `mosaic-emit-paint/src/lib.rs:81` |
| GPUI | a `Render` implementation returning elements; `div()` with flexbox style methods (`.flex()`, `.flex_col()`, `.gap_*`, `.p_*`, `.w()`), `uniform_list`, `img`, `svg`; layout by the `taffy` crate | GPUI documentation; `taffy` is a direct dependency (§8.2) |

SwiftUI is the closest to a kit already. The generated file carries private
helpers such as `_mosaicText` and `_mosaicButton`, which wrap the toolkit call
(`E/swiftui:4403`, `:4408`). They are private to each generated file, so they
cannot be swapped.

### 3.3 Text and fonts

| Backend | Call | Where |
|---|---|---|
| SwiftUI | `.font(.system(size:, design: .monospaced))` | `E/swiftui:2861`, `:2874` |
| Compose | `FontFamily`, `sp` units | `E/compose:589`, `:636` |
| Flutter | `Theme.of(context).textTheme` | `E/flutter:1134` |
| Qt | `font.pixelSize`, and `QFont` in the generated `main.cpp` | `E/qt:1796`, `:1068` |
| XAML | `FontFamily` as an attribute | `E/xaml:2134` |
| GPUI | text style methods on elements; shaping by `cosmic-text` on Linux, fonts found through `fontdb` and fontconfig | GPUI documentation; §8.2 |

No backend measures text through a Mosaic interface. Text metrics are whatever
the toolkit computes.

### 3.4 Input and focus

| Backend | Call | Where |
|---|---|---|
| SwiftUI | `TextField(`, `TextEditor(`, `@FocusState`, `.focused`, `.onSubmit`, `.onHover` | `E/swiftui:6212`, `:6073`, `:1526`, `:1537`, `:6252`, `:1517` |
| Compose | `BasicTextField`, `FocusRequester`, `Modifier.focusRequester`, `onKeyEvent` | `E/compose:422`, `:507`, `:794`, `:543` |
| Flutter | `TextEditingController(`, `CallbackShortcuts(`, a `KeyEvent` handler | `E/flutter:6383`, `:6550`, `:2437` |
| Qt | `TextField {`, `activeFocusOnTab`, `Keys.onPressed`, `forceActiveFocus()`, `DragHandler` | `E/qt:8719`, `:6133`, `:6154`, `:7053`, `:6017` |
| XAML | `FocusManager.GetFocusedElement(XamlRoot)`, `OnKeyDown`, `DragStarting`, `Tapped` handlers | `E/xaml:6461`, `:6650`, `:6861`, `:5107` |
| React | `onKeyDown` | `E/react:2029` |
| Web component | `element.focus({ preventScroll: true })`, `addEventListener` | `E/webcomponent:1156`, `:496` |
| GPUI | `.on_click`, `.on_key_down`, actions and key bindings, `FocusHandle` with `.track_focus`. **GPUI ships no text field.** Text entry is built on its input-handler trait, which carries the IME calls | GPUI documentation |

No existing backend handles IME composition explicitly. Each relies on the
toolkit's text field. GPUI is the opposite: with no stock text field, the
adapter must write one, so `HostInput` on GPUI is real work (§8.4).

### 3.5 Accessibility

| Backend | Call | Where |
|---|---|---|
| SwiftUI | `.accessibilityLabel`, `.accessibilityAddTraits(.isHeader)`, `NSAccessibility.post` with `NSApp` | `E/swiftui:4641`, `:4644`, `:3842`–`:3843` |
| Compose | `Modifier.semantics { heading() }`, `contentDescription`, `liveRegion` | `E/compose:8570`, `:597`, `:602` |
| Flutter | `Semantics(`, `SemanticsService.announce` | `E/flutter:1122`, `:2340` |
| Qt | `Accessible.name` | `E/qt:5884` |
| XAML | `AutomationProperties.Name`, a custom `AutomationPeer` | `E/xaml:5320`, `:6090` |
| React | an `aria-live="polite"` region | `E/react:906` |
| GPUI | `accesskit` is a direct dependency of `gpui` 0.3.0, and `accesskit_unix` of its Linux platform crate. How much of the tree it exposes is not known here | §8.2; to be checked in brick G1 |

### 3.6 Lifecycle

| Backend | Call | Where |
|---|---|---|
| SwiftUI | `.onAppear` on the root | `E/swiftui:587` |
| Android | `onCreate`, `onDestroy` in the generated activity | `AB:4600`, `:4608` |
| Flutter | `WidgetsBinding.instance.addPostFrameCallback` to start | `E/flutter:952` |
| XAML | `root.SizeChanged += StartRuntimeOnceLaidOut` | `E/xaml:9037` |
| GPUI | `Application::run`, a window-close callback, an app-quit hook | GPUI documentation |

**Verified absent.** A search of `AB`, the nine emitter pipelines and every
host template for `scenePhase`, `didEnterBackground`, `willResignActive`,
`onPause`, `onStop`, `LifecycleEventObserver`, `AppLifecycleListener`,
`didChangeAppLifecycleState`, `visibilitychange`, `pagehide`, `Suspending` and
`onSaveInstanceState` found nothing. UI38 §6 lists a lifecycle effect family
(opened, foregrounded, backgrounded, close requested) and UI38 §7 item 7
requires hosts to forward it. No host forwards pause or resume today.

### 3.7 Navigation and back

| Backend | Call | Where |
|---|---|---|
| SwiftUI | `.sheet(isPresented:onDismiss:)` for dialogs | `E/swiftui:8201` |
| Compose | `androidx.compose.ui.window.Dialog` | `E/compose:651` |
| Flutter | `Navigator.of(context, rootNavigator: true)` | `E/flutter:8450` |
| Qt | `Popup {` | `E/qt:7715` |
| GPUI | no navigation concept; a dialog is an element drawn above the rest. Desktop only, so no system back | GPUI documentation |

**Verified absent.** A search of the same files for `BackHandler`,
`PredictiveBack`, `onBackPressed`, `PopScope`, `WillPopScope`, `popstate`,
`Key_Back` and `BackRequested` found nothing. No backend handles the system
back action. On Android that means back leaves the app with a dialog open.
This is the first bug class a platform profile would report (§5.2).

### 3.8 Windowing and size classes

| Backend | Call | Where |
|---|---|---|
| SwiftUI | `WindowGroup(`, `@Environment(\.colorScheme)`, `GeometryReader` | `E/swiftui:580`, `:669`, `:678` |
| Android | `android:configChanges="orientation|screenSize|…"`, `setContent { … }`, `isSystemInDarkTheme()` in the environment report | `AB:4414`, `:4544`, `:9035` |
| Compose desktop | `application {` | `AB:8761` |
| Flutter | `MediaQuery.sizeOf`, `MediaQuery.platformBrightnessOf`, `runApp` | `E/flutter:599`, `:603`, `:714` |
| Qt | `QQuickView`, `mosaicObserveEnvironment(view, host)` | `AB:6712`, `:6715`; `E/qt:677` |
| XAML | `_window.Activate()`, `ActualThemeChanged`, `SizeChanged` | `E/xaml:9715`, `:9110`, `:9037` |
| GPUI | `open_window` with window options; the window's bounds, scale factor and appearance, each with a change observer | GPUI documentation |

Safe areas: `SafeArea(` appears once, in Flutter (`E/flutter:8095`). A search
for `WindowInsets`, `safeDrawing`, `enableEdgeToEdge` and `ignoresSafeArea` in
`AB` and the pipelines found nothing else.

The Android manifest line matters for the fakes. By declaring those
`configChanges`, the app tells Android *not* to recreate the activity on
rotation. A fake Android must read that declaration from the generated manifest
and behave accordingly, or it will test a rotation path the real app never
takes.

### 3.9 Clipboard and files

| Backend | Call | Where |
|---|---|---|
| macOS | `NSOpenPanel()` | `T/swiftui/MosaicPlatformEffects.swift:107` |
| iOS | `UIDocumentPickerViewController` | `T/swiftui/MosaicPlatformEffects.swift:1263` |
| Compose desktop | `java.awt.FileDialog`, `SwingUtilities` | `T/compose/MosaicPlatformEffects.kt:21`, `:27` |
| Android | `ContentResolver`, `ActivityResultLauncher`, a custom `ActivityResultContract` | `T/compose/android/MosaicPlatformEffects.kt:42`, `:52`, `:64` |
| Flutter | `package:file_selector` | `T/flutter/mosaic_platform_effects.dart:29` |
| Windows | `File.Replace`, `stream.Flush(flushToDisk: true)` | `T/xaml/MosaicPlatformEffects.cs:761`, `:717` |
| Qt | `QFileDialog::getOpenFileName`, POSIX `::open(… O_NOFOLLOW …)` | `T/qt/MosaicPlatformEffects.cpp:304`, `:177` |
| Web | `showSaveFilePicker`, `document.createElement('a')` through an injected `environment` | A3 §9.1 (`mosaic-file-effects.mjs:247`, `:284`) |
| GPUI | path prompts for open and save, clipboard read and write, open a URL. On Linux the dialogs go through desktop portals (`ashpd`) | GPUI documentation; §8.2 |

File dialogs are the best seam in the code today: `MosaicFileDialogs` is an
interface on five hosts (`T/compose/MosaicPlatformEffects.kt:33`,
`T/xaml/MosaicPlatformEffects.cs:94`, and A3 §9.2 for the rest). It is one
shape per language, not one shared contract.

Clipboard: a search for `UIPasteboard`, `NSPasteboard`, `ClipboardManager`,
`LocalClipboard`, `navigator.clipboard`, `QClipboard` and `DataPackage` matched
only inside `E/xaml`. UI38 §6 lists clipboard as a standard effect; five of six
hosts have no code for it.

### 3.10 Timers and clocks

| Host | Call | Where |
|---|---|---|
| Swift | `TimeZone.current.secondsFromGMT()` | `T/swiftui/MosaicRuntimeHost.swift:190` |
| Kotlin | `TimeZone.getDefault().getOffset(System.currentTimeMillis())` | `T/compose/MosaicRuntimeHost.kt:224` |
| Dart | `DateTime.now()` | `T/flutter/mosaic_platform_effects_core.dart:1597` |
| C# | `TimeZoneInfo.Local.GetUtcOffset(DateTime.Now)`, `Stopwatch.GetTimestamp()` | `T/xaml/MosaicRuntimeHost.cs:695`, `:55` |
| Qt | `QDateTime::currentDateTime().offsetFromUtc()` | `T/qt/MosaicHost.cpp:90` |
| GPUI | timers on its background executor | GPUI documentation |

No host has a clock interface. App cores also read the wall clock directly
(UI92 finding 16, #22283).

### 3.11 Threading

| Host | Call | Where |
|---|---|---|
| Swift | `DispatchQueue.main.async`, `DispatchQueue.global(qos:)` | `T/swiftui/MosaicRuntimeHost.swift:483`, `T/swiftui/MosaicPlatformEffects.swift:1092` |
| Android | `android.os.Looper` | `T/compose/android/MosaicPlatformEffects.kt:49` |
| Dart | `runOnUi = scheduleMicrotask` (a parameter with a default) | `T/flutter/mosaic_platform_effects_core.dart:1908` |
| C# | `Func<Action, bool> runOnUi` (a parameter), `DispatcherQueue.TryEnqueue` in generated code | `T/xaml/MosaicPlatformEffects.cs:819`, `E/xaml:6305` |
| Qt | `QMetaObject::invokeMethod` | `T/qt/MosaicHost.cpp:685` |
| GPUI | a foreground and a background executor; `spawn` on each | GPUI documentation |

The C# and Dart `runOnUi` parameters are the pattern this spec generalises.

### 3.12 Persistence and paths

| Host | Call | Where |
|---|---|---|
| Swift | `MOSAIC_APP_STATE_PATH`, `.applicationSupportDirectory`, POSIX `rename` | `T/swiftui/MosaicRuntimeHost.swift:830`, `:835`, `:819` |
| Kotlin | `System.getenv("MOSAIC_APP_STATE_PATH")`, `LOCALAPPDATA`, `Files.move(… ATOMIC_MOVE)` | `T/compose/MosaicRuntimeHost.kt:832`, `:844`, `:778` |
| Android | `MosaicRuntimeHost.stateDirectory = filesDir` (a static field set by the activity) | `AB:4604` |
| Dart | `File(path)`, `writeAsStringSync(…, flush: true)`, `posix.rename` | `T/flutter/mosaic_host.dart:1250`, `:1406`; `…_core.dart:962` |
| C# | `MOSAIC_APP_STATE_PATH`, `LocalApplicationData`, `File.Move` | `T/xaml/MosaicRuntimeHost.cs:1692`, `:1694`, `:1571` |
| Qt | `MOSAIC_APP_STATE_PATH`, `QStandardPaths::writableLocation`, `QSaveFile` | `T/qt/MosaicHost.cpp:1149`, `:1151`, `:1114` |
| GPUI | none. GPUI does not persist anything; the host core does, through `StateStore` | — |

Every host writes files directly. A3 §9.3 records the result: disk full,
permission denied, rename failure, a torn write and slow storage cannot be
injected on any host.

### 3.13 Permissions

The generated Android manifest declares no `uses-permission` (a test asserts
it, `AB:16518`). Document access goes through the system picker, which needs
none. No host has a permission interface because no effect needs one yet. UI38
§6 lists notifications, which will. GPUI on desktop has no permission model;
its Linux platform crate reaches the secret service and notifications over
D-Bus (`oo7`, `notify-rust`, §8.2), which Mosaic would not use.

### 3.14 Loading the app library

| Host | Call | Where |
|---|---|---|
| Swift | `ProcessInfo.processInfo.environment["MOSAIC_APP_LIBRARY"]`; static link on iOS, `dlopen` on macOS | `T/swiftui/MosaicRuntimeHost.swift:153`; `T/swiftui/CMosaicRuntime.c:6` |
| Kotlin | `Native.load(library, MosaicNativeApi::class.java)` (JNA) | `T/compose/MosaicRuntimeHost.kt:957`, `:84` |
| Dart | `Platform.environment['MOSAIC_APP_LIBRARY']`, `DynamicLibrary.open`, `DynamicLibrary.process` | `T/flutter/mosaic_host.dart:631`, `:633`, `:648` |
| C# | `Environment.GetEnvironmentVariable("MOSAIC_APP_LIBRARY")`, `NativeLibrary.TryLoad`, and a static `State = Load()` | `T/xaml/MosaicRuntimeHost.cs:729`, `:739`, `:153` |
| Qt | `qEnvironmentVariable("MOSAIC_APP_LIBRARY")`, `QLibrary`, `library_.load()` | `T/qt/MosaicHost.cpp:55`, `:27`, `:411` |
| GPUI | none. The app core is a Rust crate linked into the same binary. There is no library to find | §8.3 |

Five hosts read the library path from the process environment (UI92 finding
17, #22284). The SwiftUI *view* finds its host by reflection,
`NSClassFromString("App.MosaicHost")` (`E/swiftui:886`, A2 §9.1). Both are
service locators, which CLAUDE.md rule 16 rules out.

### 3.15 What the inventory says

1. The generated views are the whole problem for tier B. Nothing in them can
   compile on Linux today, except the web output and the paint scene.
2. The host templates are closer. File dialogs, the effect host and `runOnUi`
   are already injected. Storage, clocks, library loading and the UI thread
   are not.
3. Some hosts already run off-device. The Kotlin host compiles with `kotlinc`
   and runs on a plain JVM against the conformance library
   (`mosaic-app-bindings/tests/compose_effect_completion.rs:292`). The Dart
   effects core imports no Flutter. The Swift driver is fenced to macOS
   (`tests/swift_effect_completion.rs:8`) because the host uses `@objc`,
   `NSDictionary` and `NSObject` (23 lines in `MosaicRuntimeHost.swift`),
   which need the Objective-C runtime that Linux does not have.
4. Several platform behaviours are simply missing: back, pause and resume,
   safe areas outside Flutter, clipboard. A fake cannot test code that does not
   exist, but a profile-driven vector can report that it is missing. That is
   useful on the first day.
5. GPUI is the one backend with nothing to migrate and nothing to load. It is
   also the one where the toolkit gives the least: no text field, and
   accessibility of unknown depth.

## 4. Rules

Each rule rules something out. They refine UI92's R2, R3, R7 and R9 for fakes.

| # | Rule | Rules out |
|---|---|---|
| F1 | **Generated code imports only Mosaic modules.** A generated view imports its language's `mosaic-kit` package and nothing from a toolkit. A source scan checks the import lines. | `import SwiftUI` or `use gpui::` in a generated view |
| F2 | **Only adapters import the platform.** Adapters are small, counted, and held by a shrink-only size ratchet. | Logic in an adapter |
| F3 | **One contract, declared once** (§6). Each language's interface is generated from it, or is a mirror checked against it. | Six hand-written shapes of `MosaicFileDialogs` |
| F4 | **Every port has a fake in every language that has an adapter**, and both run the same vectors (§9). | A port tested only on a device |
| F5 | **A fake is test-only code and never ships** (VER00 §6.1). The choice of implementation is made at compile time (§12). There is no flag, environment variable or setting that selects a fake. | A release build that can be switched to a frozen clock |
| F6 | **Ports are passed in.** The composition root builds adapters and passes them down. Nothing finds a port through a global, a static field, reflection or the environment (CLAUDE.md rules 16 and 20). | `NSClassFromString`, `MosaicRuntimeHost.stateDirectory = …`, `MOSAIC_APP_LIBRARY` |
| F7 | **Ports carry scope, not authority** (§13). A port is bound to exact resources when it is built. It has no operation that takes a path. | A `StateStore` that can write any file |
| F8 | **A quirk is a table row with a source.** Every platform behaviour a profile encodes cites a recorded observation from a real device (§9.3). A row without one is labelled `unverified` and counted. | A fake that encodes what someone remembers about iOS |
| F9 | **Fail closed** (UI92 R7). A vector that did not run reports `not-live`. A missing toolchain fails the lane that needs it. | Skip counted as pass |
| F10 | **Every escape teaches the fakes** (§10.2). A bug that reached a device is not closed until a vector fails without its fix, or the ledger says why no fake can see it. | Fixing a device bug and leaving the fake as blind as before |
| F11 | **Say what a tier does not prove.** Every tier's report names the bug classes it cannot see (§5.5). | "Passes on fake iOS" read as "works on iOS" |
| F12 | **An emitter only prints text.** No emitter crate depends on a toolkit, GPUI included. | `gpui` in `mosaic-emit-gpui`'s dependency tree |
| F13 | **Everything gets the CWE treatment, no excuses** (owner, 2026-12-26: "Everything should get the CWE treatment. No excuses. And everything should also get fault injection treatment"). Every crate and package this spec creates or touches, including emitters, kits, adapters, fakes, the simulator, profile tables, the vector format and its runner, the reconciliation report, and the in-repo engine crates of §8.7, ships a weakness matrix: each plausible CWE class for its inputs, outputs and boundaries, with a test proving resilience and a negative control. A class is marked not applicable only with a reason a reviewer can check. | "It only prints text", "it's test code" or "it's a fake" as a reason to skip |
| F14 | **Everything gets fault injection.** Every component names the faults it can meet and tests recovery or a clean typed error, never a panic, a hang or silently wrong output. That includes the fakes and the test harness themselves: a vector file that is truncated or hostile, a fake that lies, a profile row that contradicts another, a recorder that runs out of memory, a device lane that hangs. | A fault plan that covers ports but not the tools that test them |

## 5. Three tiers

```
                      one contract (§6) + one vector corpus (§9)
                                     │
       ┌─────────────────────────────┼──────────────────────────────┐
       ▼                             ▼                              ▼
  Tier A                        Tier B                         Tier C
  Rust simulator                generated code + fake           real device,
  + platform profiles           host, in its own language,      emulator or
  (semantic tree, no            compiled and run on Linux       simulator
   target language)
  milliseconds per vector       seconds per package             minutes per run
  every PR that touches         every PR that touches           REQUIRED: on the
  Mosaic                        that language's packages        cadence of §11.4
            └────── the filter: 80% or more ──────┘   └── the ground truth ──┘
```

Tiers A and B are a filter in front of tier C. They do not replace it. A change
reaches a device only after it has passed them, so device time is spent on what
only a device can show.

### 5.1 Tier A: a Rust simulator with platform profiles

Tier A never compiles Swift or Kotlin. It runs the **semantic structure** the
emitters print from: the view tree, its bindings and its events. A profile
makes that structure behave like one platform.

It has two levels, because one of them can start today.

| Level | Input | Needs | Can start |
|---|---|---|---|
| **A1 protocol** | the app core, through the `MosaicApp` trait | nothing new; UI92's `mosaic-sim-host` (R0) | now |
| **A2 views** | the resolved semantic tree for a component | UI92's B4 lowering core, which does not exist (UI92 finding 10) | after B4, or for one primitive in the pilot |

A1 drives events, effect completions, snapshots, restores and lifecycle through
the runtime with a profile's lifecycle machine. It tests app cores and the host
core. A2 adds the view tree: it mounts a component, walks focus order, fires
input, resizes, and asserts on the tree and on what was dispatched.

### 5.2 A profile is data

A profile is a table, not code. It is the reviewable statement of "what iOS
does". One file per profile, in a new crate `mosaic-platform-profiles`.

| Table | What a row says | Example rows |
|---|---|---|
| **Back** | where back comes from and what it must do | `android-phone`: a system back event exists; with a dialog open it closes the dialog; at the root it leaves the app. `ios-phone`: no system back; an edge swipe exists only inside a navigation stack. `web`: history `popstate`. `windows`, `macos`, `gpui-desktop`: none. |
| **Lifecycle** | the state machine and which transitions give notice | `android`: created → started → resumed → paused → stopped → destroyed; the process may die after `stopped` with no further call. `ios`: active → inactive → background → suspended; termination from suspended gives no notice. `desktop`: close requested, then closed. `web`: hidden, frozen, discarded. |
| **Safe areas** | insets by device class and orientation | `ios-phone` portrait: top and bottom insets; landscape: left and right. `android`: status bar, navigation bar, display cutout, and the IME inset. |
| **Size classes** | how a window size maps to UI48 §4's `compact`, `regular`, `expanded` | the default 600 and 1024 thresholds, in density-independent units, and each platform's own native concept |
| **Density** | the scale factors the platform reports | `1`, `1.25`, `1.5`, `1.75`, `2`, `3`; whether a move between monitors changes it at run time |
| **Text input** | the events a text field produces | committed text, composition start, update and commit (IME), autocorrect replacing a range, a paste, dictation, a hardware Return, a soft-keyboard action key |
| **Focus** | traversal order and what takes focus | tab order, whether a button takes keyboard focus (macOS depends on a system setting), where focus goes when a dialog closes |
| **Appearance** | which preferences can change while running | dark mode, text scale, reduced motion, right-to-left |
| **Config changes** | what the platform does on rotation or resize | `android`: recreate the activity unless the manifest declares the change (§3.8); others: resize in place |
| **Declared in the shell** | facts the simulator reads from the generated project | the manifest's `configChanges`, the Info.plist orientations (`mosaic-ios-project/src/lib.rs:758`, `:762`) |

Initial profiles: `android-phone`, `android-tablet`, `ios-phone`, `ipados`,
`macos`, `windows`, `linux-qt`, `flutter-<each of those>`, `web-desktop`,
`web-mobile`, and `gpui-linux`, `gpui-macos`, `gpui-windows`. A profile is a
platform *and* a device class, because the phone and the tablet differ exactly
where bugs hide.

### 5.3 Tier B: generated code against a fake host, in its own language

Tier B compiles the real generated source with the real compiler for that
language, on Linux, and links it to a fake kit and fake host ports written in
that language. It catches what tier A cannot: the generated code not compiling,
a type error in a binding, a wrong optional, a closure that captures the wrong
value.

What can and cannot exist on Linux, per language:

| Language | Runs on Linux | Cannot exist on Linux | So the wrapper must hide |
|---|---|---|---|
| **Swift** | the compiler, the standard library, Foundation (the open-source one) | SwiftUI, UIKit, AppKit, Combine, the Objective-C runtime (`@objc`, `NSClassFromString`, `NSDictionary` bridging) | `View`, `@ViewBuilder`, every property wrapper (`@State`, `@FocusState`, `@Environment`, `@Published`), every modifier, `Binding`, and all `@objc` in the host |
| **Kotlin** | `kotlinc` and the JVM; the Compose *runtime* (a plain JVM library); Compose desktop | `android.*`, `androidx.activity`, `ContentResolver`, `Looper`, the Android lifecycle | everything Android; and either `@Composable` itself or nothing of it (decision O3) |
| **C#** | .NET and plain C# | `Microsoft.UI.Xaml`, the XAML compiler, `{x:Bind}` compilation, `DispatcherQueue`, UI Automation | the code-behind's toolkit calls. **The `.xaml` markup itself cannot run** |
| **Dart** | the Dart VM; with the Flutter SDK, `flutter test` | `package:flutter` under the plain Dart VM (it needs `dart:ui`) | either every widget type, or nothing if the lane uses `flutter test` (decision O4) |
| **C++** | the compiler and standard library; Qt itself, headless | QML without Qt. There is no "QML without Qt" | every `Q*` type in the host logic |
| **JS/TS** | Node, and the repo-owned `DomPort` fakes | a browser's layout and real events | the DOM, which `DomPort` already hides |
| **Rust (GPUI)** | everything. The generated code and the fake are ordinary Rust, with no GPU, display or `gpui` crate | a window and a GPU, on a plain CI runner | every `gpui` type: elements, `Window`, `App`, `Context`, entities, focus handles |

Five honest consequences:

1. **Swift is the cleanest hard case.** The generated view becomes a generic
   function over a kit protocol, with no SwiftUI type in its signature. All
   SwiftUI state (`@FocusState`, hover, the text field's binding) moves
   *inside* the adapter's primitive views. The generated code is then pure:
   props in, kit nodes out. It compiles with `swiftc` on Linux.
2. **XAML is the worst case.** The view is markup that only the WinUI compiler
   on Windows can compile. Tier B for Windows covers the code-behind and the
   host. The markup is covered by tier A plus a structural check in Rust (well
   formed, every element and attribute in a table of known WinUI names). Real
   compilation stays in the Windows lane. This is a real gap, and §5.5 and
   §10.3 show it in the numbers.
3. **Qt runs on Linux for real.** CI already builds and launches Qt apps
   headless (A3 §5). For Qt, "tier B" is the real toolkit with fake *host
   ports* injected through the QML context, where `mosaicHost` is already
   injected (A2 §9.1). There is no fake QML engine and this spec proposes none.
4. **Flutter is in between.** `flutter test` runs the real framework on a fake
   engine, headless, on Linux, and CI already uses it. That is a tier-B lane
   that exists. A pure-Dart kit would be faster and need no Flutter SDK, but it
   would test less.
5. **For GPUI, tiers A and B meet.** The generated code is Rust and so is the
   simulator, so the tier-A tree type *is* the tier-B recording kit. Tier B
   adds only what the compiler adds: that the generated Rust type-checks.

### 5.4 Tier C: real devices and emulators, required

Tier C is the ground truth, and it always runs. It is today's CI lanes: the
Android emulator, the iOS simulator, macOS, Windows, Qt and Flutter (A3 §5),
plus a GPUI lane (§8.5). Three things change:

- it runs **adapter suites**: one per adapter, covering every port operation
  once, on the real platform;
- it runs every **`realizable` vector** (§9.1), so each one has a fake result
  and a real result to compare;
- it **records observations** for the profiles (§9.3) and is the source of
  every **escape** (§10).

Whole-product UI flows stay too. They are how escapes are found. §11.4 gives
the cadence.

### 5.5 What each tier catches and misses

| Bug class | A | B | C |
|---|---|---|---|
| Wrong tree for given props; a missing branch; a prop that reaches nothing | yes | yes | yes |
| Wrong event dispatched; events for removed nodes; re-entrancy | yes | yes | partly (hard to force) |
| Back, pause, resume, process death and restore handled wrongly or not at all | yes | yes (host logic) | yes, slowly |
| Layout breaks at a size class or safe area | structure only | structure only (Flutter and Qt: real layout) | yes |
| State lost on rotation or resize | yes | yes | yes |
| Storage faults, picker cancelled, permission denied, clock jumps | yes | yes | almost never (cannot be forced) |
| Hostile text, huge lists, malformed payloads | yes | yes | partly |
| Generated code does not compile | no | **yes** (not XAML markup) | yes |
| Binding type errors, wrong optionals, closure capture, language limits (JVM method size) | no | yes | yes |
| A profile's quirk table is wrong | no (it trusts the table) | no | **yes** (it is the source) |
| Adapter maps an operation to the wrong toolkit call | no | no | **yes** |
| **Rendering pixels**: clipping, overlap, fonts, contrast, animation | no | no | yes |
| **Real GPU and drivers**; a renderer that fails on one vendor | no | no | yes, on that hardware only |
| **OS-version and toolkit-version quirks** | only once observed and tabled | same | yes |
| Real IME, real screen reader output, real gestures | modelled | modelled | yes |
| **Performance and memory on real hardware** | no | no | yes |
| **Store, signing, packaging, SDK selection** | no | no | yes |

The five rows in bold on the left are the classes no fake reaches. They are why
tier C is required, and §11.4 schedules it for them. The claim for tiers A and
B is the top of the table: **logic and contract bugs**, on every pull request,
in seconds, including faults no device run can force.

## 6. One contract, declared once

### 6.1 Two kinds of port

| Kind | Examples | Why it differs |
|---|---|---|
| **Host ports** | `StateStore`, `Documents`, `Clock`, `Scheduler`, `RuntimeLibrary`, `Lifecycle`, `Clipboard`, `Environment`, `Announcer`, `Diagnostics`, `Navigation`, `Permissions` | They grant authority over something outside the program. |
| **The `Kit`** | one operation per kernel primitive | It draws. It carries text and structure, not authority over files or the network. |

### 6.2 Host ports in Warrant, as far as Warrant goes today

VER38 defines how a host port is declared: a `host port` block with `grant`
rows and one `needs` or `attenuates` row per operation, at
`contracts/host-<name>/host-<name>.warrant` (VER38 §3.2, rule W3710). This spec
uses that form. Two limits apply, and both are VER38's, not this spec's:

- **The grammar does not parse `host port` yet.** VER38's own five contracts
  carry the port in `--|` comment lines beside a checkable `v1` part (VER38
  §3.4). Mosaic's contracts do the same until VER04z G4 lands.
- **No emitter exists** for any language. VER38 plans TypeScript and Go.
  Mosaic needs Swift, Kotlin, C#, Dart, C++ and Rust as well. Until an emitter
  exists for a language, its interface is a hand-written **mirror**, held to
  the contract by a drift check (VER38 §6).

So "generated from one contract" is the end state, and "mirrors that cannot
drift unnoticed" is what the first bricks deliver. Both satisfy F3.

Proposed contracts, each a separate small file:

| Contract | Grant | Operations | Replaces |
|---|---|---|---|
| `host-mosaic-state-store` | one state file and its sibling names | `read`, `write_atomically`, `quarantine` | §3.12 on all six hosts |
| `host-mosaic-documents` | handles the user picked | `choose_open`, `choose_save`, `read(max_bytes)`, `write`, `confirm_replace` | §3.9; the five `MosaicFileDialogs` |
| `host-mosaic-clock` | the clock stream | `now_millis`, `monotonic_millis`, `utc_offset_minutes` | §3.10 |
| `host-mosaic-scheduler` | the UI queue | `post`, `post_after`, `is_ui_thread`, `cancel` | §3.11 |
| `host-mosaic-runtime-library` | the bundled library only | `load`, then the seven C ABI calls | §3.14 |
| `host-mosaic-lifecycle` | the lifecycle stream | `subscribe`, yielding `opened`, `foregrounded`, `backgrounded`, `close_requested`, `restored(snapshot)` | the gap in §3.6 |
| `host-mosaic-navigation` | the back stream | `subscribe_back`, `leave_app` | the gap in §3.7 |
| `host-mosaic-environment` | the environment stream | `current`, `subscribe` (UI48 §4's six axes, plus text scale, density and safe-area insets) | §3.8 |
| `host-mosaic-clipboard` | the clipboard, read and write as separate grants | `write_text`, `read_text` | the gap in §3.9 |
| `host-mosaic-announcer` | the announcement stream | `announce(message, politeness)` | §3.5's direct `NSAccessibility.post` and `SemanticsService.announce` |
| `host-mosaic-diagnostics` | a log stream | `log(level, event)` | `print`, `qWarning`, `Debug.WriteLine` |
| `host-mosaic-permissions` | named permissions | `status`, `request` | nothing yet (§3.13); built when notifications are |

VER38's rules shape these. No operation takes a path (W3713). No result
contains a native path or descriptor (W3715). There is no factory port (W3717,
owner decision H6): each adapter has a `bind` function that only the
composition root calls.

### 6.3 The `Kit` contract

The `Kit` is not a VER38 host port. Its operations carry text and structure,
which W3713 forbids outside a stream grant. VER00 §6.3 proposes a `ui`
capability category for this, and it has not landed. So the `Kit` is declared
as:

- **the kernel roster** (UI92 B0), as data: each primitive, its typed props,
  its events and its accessibility fields. This is the single source for the
  kit interface in every language;
- an **ordinary Warrant contract** (VER37 interface profile) for what a kit
  must do: a mounted primitive reports the props it was given; an event fires
  only for a mounted node; `focus` on a removed node is a typed refusal.

This is recorded as a generation gap, as CLAUDE.md rule 17 asks. Decision O2
covers whether to wait for the `ui` category.

### 6.4 Where things live

```text
code/specs/contracts/host-mosaic-<name>/host-mosaic-<name>.warrant   the contract
code/packages/<lang>/mosaic-host-ports/        mirror or generated interfaces, per language
code/packages/<lang>/mosaic-kit/               the Kit interface, from the roster
code/packages/<lang>/mosaic-host-fake/         fakes for the host ports      (test-only)
code/packages/<lang>/mosaic-kit-fake/          the recording Kit             (test-only)
code/packages/<lang>/mosaic-kit-<toolkit>/     the adapter: the only toolkit importer
code/packages/rust/mosaic-platform-profiles/   the quirk tables (§5.2) and observations (§9.3)
code/packages/rust/mosaic-sim-host/            tier A (UI92 R0)
code/packages/rust/mosaic-host-vectors/        the corpus and its Rust runner (§9)
```

Each mirror's header carries the `warrant-sha256` of its contract. Each
`mosaic-host-ports` package checks its own digest and shape in its own BUILD.
That is a package-local check. It does not add a repository-wide job (§11).

## 7. The shape of a kit, per backend

The rule is the same everywhere: generated code is a function of props and a
kit, and returns the kit's node type. What differs is how each language makes
that free at run time (§12) and how much of the toolkit's own machinery stays
visible.

| Backend | Kit shape | Fake | State that moves into the adapter |
|---|---|---|---|
| **SwiftUI** | `protocol MosaicKit { associatedtype Node; func button(…) -> Node; … }`. A generated view is `func render<K: MosaicKit>(_ kit: K, _ props: Props, dispatch: …) -> K.Node` | `RecordingKit` with `Node = RecordedNode`, a plain value tree | focus (`@FocusState`), hover, text-field bindings, sheet presentation |
| **Compose** | an interface whose methods are `@Composable`, passed as a parameter (decision O3) | a recording `Applier` over the Compose runtime, which is a plain JVM library; or a plain generic kit | `FocusRequester`, `LaunchedEffect`, `remember` |
| **Flutter** | `abstract class MosaicKit<N>`; the adapter has `N = Widget` | `flutter test` with fake ports, or a pure-Dart `RecordingKit` (decision O4) | controllers, focus nodes |
| **Qt** | a QML module `Mosaic.Kit` with one component per primitive; generated QML imports only that | real Qt headless, with fake host ports | `Keys`, `Accessible`, handlers |
| **WinUI** | a `Mosaic.Kit` control library; generated XAML uses only `mosaic:` elements; code-behind calls `IMosaicKit` and host ports | plain .NET for code-behind and host; tier A for markup | `FocusManager`, `DispatcherQueue`, automation peers |
| **Web** (React, web component, HTML) | a kit over `DomPort` (BR04 §5) | the `dom-port` recording and hostile fakes, which exist | none; the DOM port holds it |
| **Paint** | already a value: `PaintScene` | not needed | none |
| **GPUI** | `trait Kit { type Node; fn button(…) -> Self::Node; … }`. Generated Rust is `fn render<K: Kit>(kit: &K, props: &Props, dispatch: …) -> K::Node` | a Rust `RecordingKit`, which is also tier A's tree type | entities, focus handles, the text-input handler, `cx.notify()` |

**Project shells are composition roots.** The generated `Activity`, `App`,
`main.cpp`, `main.dart` and (for GPUI) `main.rs` become the one place that
builds adapters, binds their scopes and passes them in. A shell contains no
logic, so a test replaces it whole with a test root that passes fakes.

**Host logic is written once.** UI92 decision D4 recommends one Rust
`mosaic-host-core` behind the C ABI. This spec assumes it and benefits from it:
the host ports then cross the ABI as a table of callbacks, each language's
adapter is thin, and tier A tests the same host logic that ships. If D4 goes
the other way, each language's host is tested in tier B instead, and the
shared vectors (§9) become the only thing holding six hosts together.

## 8. GPUI, a backend built on the ports from the start

GPUI is the Rust UI framework from the Zed editor. The owner has made it a
backend. Because no GPUI emitter exists, it is the first backend that can obey
every rule in §4 from its first commit, with nothing to migrate.

### 8.1 The pieces

```
 mosaic-emit-gpui            prints Rust text. Depends on no toolkit (F12).
        │ prints
        ▼
 generated crate             `use mosaic_kit::Kit;`  and nothing from gpui (F1).
   fn render<K: Kit>(…)      Generic over the kit.
        │ linked with one of
   ┌────┴───────────────────────────┬──────────────────────────────┐
   ▼                                ▼                              ▼
 mosaic-kit-fake               mosaic-kit-gpui                (tier A uses the
 RecordingKit                  the adapter: the ONLY crate     same RecordingKit)
 no GPU, no display,           that names `gpui`. Outside
 no gpui. Tier B.              the main Cargo workspace.
                               Tier C.
```

| Piece | Crate | Depends on `gpui` | New |
|---|---|---|---|
| Kit trait | `rust/mosaic-kit` | no | yes |
| Recording kit | `rust/mosaic-kit-fake` (test-only) | no | yes |
| Host port traits and fakes | `rust/mosaic-host-ports`, `rust/mosaic-host-fake` | no | yes |
| **Emitter** | **`rust/mosaic-emit-gpui`** | **no** | yes |
| Project scaffold | split out of the artifact builder, as UI92 B5 asks; a `gpui` arm in the meantime | no (it prints a `Cargo.toml` that names the adapter) | yes |
| Adapter | `rust/mosaic-kit-gpui` | **yes, the only one** | yes |
| Generated app | under the build output, not in the repository | through the adapter | — |

**Is a `mosaic-emit-gpui` crate needed? Yes.** It is a sibling of the nine
that exist and has their shape:

- it exports `from_pipeline(interface: &MosmodelComponent, layout: &LayoutDef,
  style: &StyleDef)` and `from_pipeline_with_options(…, options: &EmitOptions)`,
  as `mosaic-emit-swiftui` does (`E/swiftui:3544`, `:400`; re-exported at
  `mosaic-emit-swiftui/src/lib.rs:105`);
- it is added to `mosaic-compile`'s dependencies, next to the others
  (`mosaic-compile/Cargo.toml:15`–`:27`), and to `Backend::ALL`, from which the
  command line's backend list is derived (`mosaic-compile/src/main.rs:222`,
  `:1518`);
- it obeys the same component-name check as the others. Today that check has
  one test on `main`, `style_component_name_mismatch_is_reported`
  (`mosaic-compile/src/main.rs:2138`). The cross-emitter test
  `mosaic-compile/tests/emitter_name_mismatch.rs` and the "L2" name check are
  **not on `origin/main` at this commit**; they come with the fix for
  #23592 (branch `claude/compose-name-mismatch-1798279057`), which makes
  every emitter refuse a layout written for another component and echo both
  names bounded and escaped. When that lands, GPUI gains its rows there, and
  brick G3's exit test requires it;
- unlike the nine, it prints against the `Kit` from the start, so it is the
  first emitter whose golden output passes the F1 import scan.

### 8.2 The dependency, measured

Checked on crates.io on 2026-12-26, without building. The lock file was
resolved from the registry index in a scratch directory, then deleted.

| Fact | Value |
|---|---|
| On crates.io | yes: `gpui` |
| Newest version | `0.3.0`, published 2026-12-09; before it `0.2.2` (2025-10-22) |
| Licence | Apache-2.0 for `gpui` itself. Licences of the transitive set were not audited |
| Repository | `github.com/zed-industries/gpui` |
| Direct dependencies of `gpui` | 60 required, 17 optional. Among them `taffy` (layout), `accesskit`, `image`, `resvg`, `usvg`, `lyon_path`, `serde`, `futures`, `smallvec`, `slotmap`, `icu_segmenter`, and five `gpui_*` support crates |
| Platform code | not in `gpui`. A second crate, `gpui_platform` 0.3.0, selects `gpui_platform_linux`, `_macos`, `_windows`, `_ios` or `_web` by target |
| Linux platform crate | 36 direct dependencies, including `x11rb`, `wayland-client`, `xkbcommon`, `calloop`, `ashpd` (portals), `oo7` (secret service), `notify-rust`, `accesskit_unix` |
| Linux renderer | `gpui_renderer_wgpu`: `wgpu`, `cosmic-text`, `swash` |
| **Whole resolved graph** | **583 packages** for `gpui` + `gpui_platform`, all targets and features in the lock. The Linux-only subset was not computed |
| A test platform | `gpui` has a `test-support` feature. From its documentation it provides a platform with no window and no GPU and a deterministic scheduler. Not verified here |

System libraries a Linux build and run need, **inferred from the crate names in
the lock, not from a build**:

| Need | From |
|---|---|
| a Vulkan loader and a driver (or GL through EGL) | `wgpu` 31, `ash`, `khronos-egl` |
| `libxkbcommon`, with its X11 part | `xkbcommon` |
| `libxcb` | `x11rb`, `as-raw-xcb-connection` |
| `libwayland-client` | `wayland-client`, `wayland-backend` |
| fontconfig and at least one font | `yeslogic-fontconfig-sys`, `fontdb` |
| a D-Bus session, for portals | `zbus`, `ashpd` |

583 packages is a large number for a repository whose rule is no new
dependencies. §8.6 says how it is confined, and decision O6 puts it to the
owner.

### 8.3 What the wrapper hides, and what GPUI does not give

| Concern | GPUI API (from its documentation) | Mosaic port | Note |
|---|---|---|---|
| Views and layout | `Render`, `div()`, style methods, `uniform_list` | `Kit` | a close fit: GPUI's flexbox maps onto `Row` and `Column` |
| Text input | an input-handler trait; **no text field** | `Kit::input` | the adapter must implement a text field. This is the largest single piece of the adapter and needs its own size allowance under F2 |
| Focus and keys | `FocusHandle`, actions, key bindings | `Kit` (focus, key events) | |
| Accessibility | `accesskit` underneath; coverage unknown | `Kit` fields, `Announcer` | must be measured in G1 before any `native-complete` claim (UI38 §8) |
| Window, appearance, scale | window options, bounds, appearance observers | `Environment` | |
| Files, clipboard, URLs | path prompts, clipboard item read and write | `Documents`, `Clipboard` | |
| Timers and threads | foreground and background executors | `Scheduler`, `Clock` | |
| Lifecycle | window-close and app-quit hooks | `Lifecycle` | desktop only: no pause or resume |
| Persistence | none | `StateStore` | implemented by the host core, not by GPUI |
| Loading the app | none needed | — | the app core is linked in. `RuntimeLibrary` does not apply, which removes §3.14's problem for this backend |

### 8.4 Fakes and tiers for GPUI

| Tier | What runs | Needs |
|---|---|---|
| A | the simulator with the `gpui-linux`, `gpui-macos` or `gpui-windows` profile | Rust |
| B | the **generated Rust crate**, compiled and linked to `RecordingKit` and the fake host ports; all vectors | Rust. No GPU, no display, no `gpui` |
| B+ (optional) | the adapter on GPUI's own `test-support` platform: real GPUI element and layout code, no window | `gpui` with `test-support`; in the adapter's own lane only |
| C | the generated app with the real adapter, in a real window | a display and a GPU, or a software stand-in (§8.5) |

B+ is worth naming because it is rare: a toolkit that ships its own fake. It
tests the adapter against real GPUI layout without a GPU. It is still GPUI's
fake, not ours, so it is checked against tier C like any other.

### 8.5 Can tier C for GPUI run in CI on Linux?

Probably, but it is **not verified**. Three routes, in order of confidence:

| Route | What it is | Confidence |
|---|---|---|
| macOS runner | a real window with Metal, in the existing macOS lane | high: hosted macOS runners have a GPU path, and the SwiftUI lane already opens windows there |
| Linux with a virtual display and a software Vulkan driver | `Xvfb` or a headless Wayland compositor, plus Mesa's software Vulkan | medium: the pieces exist as Ubuntu packages; whether GPUI's renderer accepts a software adapter must be tried |
| Windows runner | a real window with the software Direct3D adapter | medium: the XAML lane already runs UI smoke tests there |

No device or phone is needed: GPUI is a desktop toolkit here. The plan is a
macOS leg first (brick G5), then the Linux software-renderer leg as its own
brick (G6) whose exit test is simply that it works, or a recorded reason why
it does not.

A software renderer is real GPUI code on a fake GPU. It catches layout and
adapter bugs. It does not catch driver bugs, which §5.5 lists as out of reach
for every tier short of the hardware itself.

### 8.6 Confining and vetting the dependency

| Rule | How |
|---|---|
| The emitter never depends on `gpui` (F12) | a test in `mosaic-emit-gpui` reads its own resolved dependency list and fails on any `gpui*` crate |
| Only one crate names `gpui` | `mosaic-kit-gpui`. A scan over the repository's `Cargo.toml` files, run from that crate's BUILD, fails on any other |
| The main workspace does not grow | `mosaic-kit-gpui` is **outside** the main Cargo workspace, with its own lock file. `cargo build --workspace` neither resolves nor compiles the 583 packages |
| The version is pinned | `gpui = "=0.3.0"` and `gpui_platform = "=0.3.0"`, with the lock file committed. An upgrade is one reviewed change that reruns the adapter suite and re-records observations (§9.3) |
| The set is reviewed | the first lock file is reviewed as a list: licences, any `build.rs` that fetches or runs tools, any crate with a native `-sys` build. The review is recorded beside the adapter |
| Its authority is declared | the adapter's `required_capabilities.json` names what GPUI does on its behalf (windows, fonts, portals over D-Bus). Features Mosaic does not use (`screen-capture`, secret storage) stay off where a feature flag allows |
| Nothing else pays for it | no library, emitter, runtime or test kit depends on the adapter. Only a generated GPUI app's `Cargo.toml` names it |

Whether to vendor the sources instead of pinning is decision O12.

### 8.7 From the GPUI adapter to our own engine

**Owner direction (2026-12-26, verbatim):** "Can we adopt some things from it
and slowly start to write our version from it?" and "I have long wanted to
write native UIs that render while also bringing things like our Paint VM
and others up to speed. This might be a good experiment for it".

**The goal is our own native renderer.** GPUI is a source of ideas and a
baseline to measure against. The experiment has two products: Mosaic apps
that render natively through our own engine, and the repository's layout,
Paint VM, text and window crates brought up to the verification bar because
an engine depends on them.

The `Kit` makes this cheap. Generated code never names `gpui`
(§8.1), so the engine behind the `Kit` can be replaced one piece at a time
without touching an emitter, a generated file or a vector. GPUI is where we
start, and what we measure our own engine against. It is not where we stay.

**The repository already holds most of the pieces.** Our engine is mostly
assembly of crates that exist, not a new framework:

| Piece of a GPUI-like engine | What GPUI does (check in brick G1) | What already exists here (`code/packages/rust/`) |
|---|---|---|
| Layout | flexbox and grid through Taffy | `layout-ir` (UI02) with `layout-flexbox`, `layout-grid`, `layout-block`, `layout-inline`, `layout-positioned` |
| Scene | a per-frame list of primitives (quads, shadows, paths, sprites, underlines), batched by kind | `paint-instructions` (P2D00), `layout-to-paint` (UI04), `paint-batch-tiles` |
| Drawing | Metal on macOS, wgpu/Vulkan on Linux, DirectX on Windows | `paint-vm-metal-c`, `paint-metal`, `paint-vm-vulkan`, `paint-vm-wgpu`, `paint-vm-direct2d`, `paint-vm-skia`, `paint-vm-cairo`, `raster3d-soft`, `paint-vm-ascii` |
| Text | shaping, a glyph atlas, line layout | `font-parser`, `glyph-parser`, `font-subset`, `text-flow`, `text-native` with `text-native-coretext` and `text-native-cairo`, `layout-text-measure-native` |
| Windows, events and input | a platform layer per OS | `window-core`, `window-appkit`, `window-win32`, `window-cadence-input`, `native-event-core` |
| Mosaic output | (none) | `mosaic-emit-paint`, which already renders a component to a scene and a PNG |

**Every crate the engine uses is brought up to the bar when it is first
used.** Many of these crates predate VER00. A stage may not borrow a crate
until that crate has, at least: unit tests at the coverage CLAUDE.md asks for;
property tests and a fuzz target over its input format (`paint-instructions`
scenes, layout trees, font files, event streams); allocation and work budgets
through `test-bootstrap`; fault injection at its host boundary (a lost GPU
device, a missing font, a window closed mid-frame); host services behind
injected interfaces (CLAUDE.md rules 16–20); and a sharded changelog. Every
crate also gets the CWE treatment and fault injection of rules F13 and F14,
with its weakness matrix recorded. That is not reserved for the obvious
parsers: a layout engine faces unbounded nesting and huge sizes, a paint VM
faces hostile scenes and a lost device, a window crate faces events out of
order, and the font and glyph parsers read untrusted files. Bringing a crate up is its own brick, done before the stage that
uses it, so the experiment raises the floor of the repository as it goes.

**What to adopt from GPUI is ideas, not code.** The ideas worth taking, each
to be confirmed against its 0.3.0 source in brick G1 before we copy the
shape:

- views own state and rebuild a light element tree each frame, while
  retained state lives elsewhere;
- one ownership model for state, with handles instead of shared pointers;
- actions bound to keys through scoped key contexts, so keyboard handling
  is data and testable;
- focus as explicit handles, not as a side effect of view order;
- a scene of a few primitive kinds, batched per kind, so drawing is cheap
  and backends are small;
- a glyph atlas shared across frames;
- separate foreground and background executors, so the UI thread never
  blocks.

GPUI is Apache-2.0, which permits copying code if its licence and notices
are kept. The default here is to re-implement ideas in our own literate
style, with our own tests. Copying a file needs a stated reason, keeps its
licence header, is listed in the crate's README, and gets its own security
review.

**The order: replace one piece at a time, with GPUI as the oracle.** Each
stage is a new `Kit` implementation, `mosaic-kit-native`, that borrows
whatever pieces are not yet ours from the stage before. Every stage runs the
same shared vectors (§9) on both kits, and the pixel and transcript
differences against the GPUI adapter are the stage's evidence. A difference
is either a bug in our engine or a recorded, reviewed divergence.

| Stage | What becomes ours | Exit test |
|---|---|---|
| E0 | nothing: the GPUI adapter (bricks G1–G7) | the pilot passes on GPUI |
| E1 | layout and scene: `layout-ir` and `layout-flexbox` lay out the `Kit` tree, and `layout-to-paint` builds the scene; drawn headless by `raster3d-soft` | every layout vector matches the GPUI adapter's geometry within a stated tolerance |
| E2 | text: `text-flow` and `text-native` shape and measure; glyphs go through a repo-owned atlas | text vectors match; the IME vocabulary of §5.2 passes on the fake |
| E3 | input, focus and actions: key contexts and focus handles over `window-cadence-input` and `native-event-core` | focus-order and keyboard vectors match the GPUI adapter |
| E4 | drawing on the GPU: the scene goes to an existing paint VM (Metal on macOS first, Vulkan on Linux) | the pixel vectors match `raster3d-soft` within a stated tolerance; frame-time cost recorded (§12) |
| E5 | windows: `window-appkit`, `window-win32` and a Linux window | the GPUI adapter is no longer linked on that platform |

GPUI is retired platform by platform, at E5 on each, and only when the
shared vectors and the escape rate (§10) on that platform are no worse than
with GPUI. Until then the GPUI adapter stays, so nothing ever depends on a
half-built engine.

**Dependencies go down, not up.** Each stage removes part of GPUI's 583
packages from the apps that use our kit. The paint VMs are not all free of
third-party crates today: `paint-vm-wgpu` depends on `wgpu`. Brick R1
measures which drawing paths are dependency-free and prefers those, in line
with the repository's rule to shrink dependencies.

## 9. Shared vectors and fake-versus-real conformance

### 9.1 One corpus

A vector is data. It has no code in any language.

```text
vector dialog_closes_on_back
  profiles   android-phone, android-tablet
  fixture    ConfirmDialog { open: true, title: "Discard draft?" }
  steps      back
  expect     dispatched [ close ]
             tree       Dialog absent
  realizable yes
  origin     profile (or: escape #<issue>)
```

| Field | Meaning |
|---|---|
| `profiles` | where the vector applies; `all` is allowed |
| `fixture` | the component and its props, or an app core and its start state |
| `steps` | events, lifecycle transitions, environment changes, clock advances, and fault-plan entries (§9.4) |
| `expect` | the tree, the dispatched events, and the port calls made, in order |
| `realizable` | whether a real device can be driven through these steps. `no` for a disk-full or a clock jump |
| `origin` | why the vector exists. An escape's issue number, when it came from one (§10.2) |

### 9.2 Who runs it

| Runner | Runs | Vectors |
|---|---|---|
| Tier A | the Rust simulator with each named profile | all |
| Tier B | each language's fake kit and fake ports, GPUI's included | all whose fixture that backend supports |
| Tier C | each real host, through a small driver that speaks the same step names | those marked `realizable` |

This fixes UI92 finding 11 ("no shared test vectors; coverage already differs
between hosts"). Every host answers the same questions, and a host that cannot
answer one says so in a recorded degradation instead of by silence.

### 9.3 Keeping the fakes honest

A fake is a claim about a platform. Four checks hold it to that claim.

1. **The same vectors, both sides.** Every `realizable` vector runs on the
   fake and on the real host. A difference fails. This is the main check.
2. **Recorded observations.** A tier-C run writes a transcript: the steps it
   took and what the real platform did, with the OS version, toolkit version,
   device and date. Transcripts are small text files committed under
   `mosaic-platform-profiles/observations/`. Every quirk row in a profile
   names the transcript it came from (F8). Tier A replays each transcript
   against its profile and must reproduce it.
3. **A ledger of known differences.** Where a fake knowingly differs from the
   platform (it has no real IME; its text metrics are a model), the difference
   is written down with its reason. The ledger is counted. A difference that
   is not in the ledger is a failure, not a note.
4. **Negative controls** (UI92 R7). Each profile has seeded-wrong variants,
   such as "Android back does nothing". At least one vector must fail on each.
   A profile that no vector can tell from a wrong one is not being tested.

Observations age. Each carries the platform version it was recorded on. The
reconciliation pass (§11.3) reports rows whose observation is older than the
newest platform version CI uses. It reports them as `stale`, not as failed.

### 9.4 Fault injection at every port

Faults are plan entries, as in VER00 §6.2, and each belongs to a port.

| Port | Faults |
|---|---|
| `StateStore` | disk full; permission denied; torn write; rename fails; slow storage (the call returns after N virtual milliseconds); a corrupt, huge or empty file; a directory where the file should be |
| `Documents` | picker cancelled; picker never answers; a hostile file name; a huge file; bytes that are not UTF-8; the provider revokes access between `choose` and `read` |
| `Clock` | a backwards jump; a forwards jump of years; a zone change; the end of the representable range |
| `Scheduler` | reordering within what the contract allows; starvation; a callback after teardown; a call from the wrong thread |
| `RuntimeLibrary` | load fails; a wrong ABI version; a panic status; an oversized or invalid-UTF-8 reply; a slow dispatch |
| `Lifecycle` | background in the middle of an awaited effect; **process death and restore** (the simulator drops the core and rebuilds it from the last snapshot the host actually wrote); a restore from a snapshot of an older schema; low-memory warnings |
| `Navigation` | back during a transition; back pressed twice; back with a dialog and a text edit in progress |
| `Environment` | **rotation in the middle of an edit**; storms of size changes; impossible sizes; a density change; dark mode toggled while a dialog is open; text scale at 200% |
| `Kit` (input) | **IME composition**: start, several updates, then commit or cancel; autocorrect that replaces a range; a paste of 1 MB; events for a removed node; re-entrant events |
| `Kit` (content) | BR04 §6's hostile text set: control characters, bidi controls, lone surrogates, template metacharacters |
| `Clipboard` | read denied; empty; a 10 MB payload; non-text content |
| `Permissions` | denied; denied permanently; granted then revoked while running |
| `Diagnostics`, `Announcer` | the sink fails; an announcement is dropped |

Low memory needs care. A fake cannot make the process short of memory in a
repeatable way. It models the two things the platform does: it sends the
warning, and it kills the process in the background. Both are lifecycle
faults above.

Fault plans are compiled out of shipped code (VER00 §6.4), as fakes are.

## 10. Measuring the 80%

### 10.1 Two numbers

Every Mosaic backend or host bug is recorded with **where it was first seen**.

| Number | Definition | Target |
|---|---|---|
| **Catch rate** | bugs first seen in tier A or B ÷ all bugs, per platform | **80% or more** |
| **Escape rate** | bugs first seen in tier C or by a user ÷ all bugs, per platform. It is 100% minus the catch rate | 20% or less |

Escapes are then split, because they call for different work:

| Kind of escape | Meaning | What it demands |
|---|---|---|
| **Reachable** | a fake *could* have caught it: a vector, a quirk row or a fake behaviour was missing or wrong | fix the fake (§10.2). These should trend to zero |
| **Unreachable** | no fake can see it: pixels, GPU drivers, an OS-version quirk not yet observed, store and signing, performance on hardware | a tier-C test, and a ledger entry (§9.3) |

The numbers are reported **per platform** (Android, iOS, iPadOS, macOS,
Windows, Qt, Flutter, web, GPUI) over a rolling window of the last 50 bugs or
90 days, whichever holds more. A platform with fewer than 20 recorded bugs
reports its count and "too few to rate", not a percentage.

### 10.2 How an escape is recorded, and what closes it

Bugs are tracked as GitHub issues (CLAUDE.md rule 9). The proposal is four
label families. No label is created by this spec.

| Label | Values | Set when |
|---|---|---|
| `mosaic-platform:` | `android`, `ios`, `ipados`, `macos`, `windows`, `qt`, `flutter`, `web`, `gpui`, `all` | the issue is filed |
| `first-seen:` | `tier-a`, `tier-b`, `tier-c`, `user` | the issue is filed. A fix found by a failing vector on a pull request, with no issue, is counted from the vector's `origin` field instead |
| `fake-escape` | present or absent | `first-seen` is `tier-c` or `user` |
| `should-catch:` | `tier-a`, `tier-b`, `unreachable` | during triage of an escape: the lowest tier that could have caught it |

An escape issue is **closed only when** one of these is true (F10):

1. **Reachable:** the fixing change adds a shared vector with
   `origin escape #<n>` that fails without the fix, **and** the fake change
   that makes the vector meaningful: a new quirk row with its observation, a
   new fake behaviour, or a new fault. The vector then runs in every tier it
   applies to, forever.
2. **Unreachable:** the fixing change adds a tier-C test that fails without
   the fix, and a ledger entry naming the class.

This is VER27 P12 (issue, failing test, fix, pin, lesson) with the fake as the
thing that learns. Each escape makes the fakes slightly more faithful, so the
reachable-escape count should fall over time. If it does not fall, the fakes
are not working and §14.2 says what happens.

The check is package-local where it can be. The corpus runner lists every
`origin escape #<n>`. The reconciliation pass (§11.3) lists closed
`fake-escape` issues that no vector and no ledger entry names. That list
should be empty.

### 10.3 A first estimate, from the repository's own history

**Method.** Three samples were read on 2026-12-26 and each bug was classified,
**by title only, by one reader, without reproducing it**, by the lowest tier
that could catch it *if a vector asserted the behaviour*:

- **A:** a prop that reached nothing, a wrong tree, a lost accessible name, a
  wrong event payload, a wrong value lowering, a state or protocol error;
- **B:** generated code that did not compile, a language limit, a crash at
  build of the view, a hostile-input injection in a runtime;
- **C:** real layout or rendering, a toolkit rejecting valid-looking markup,
  SDK selection, packaging.

| Sample | Source | Size |
|---|---|---|
| S1 | closed GitHub issues with "mosaic" in the title: 114. Of these, 59 are backend or host bugs; the rest are compiler, resolver, product or feature work. One is counted on two platforms | 60 rows |
| S2 | `FIXED` shards in `mosaic-emit-xaml/CHANGELOG.d` and `mosaic-emit-flutter/CHANGELOG.d`, less test-only entries | 26 and 59 |
| S3 | `FIXED` shards in `mosaic-app-bindings/CHANGELOG.d` (the hosts), less test-only entries | 12 |

Fix commits could not be mined: this checkout is a shallow clone whose history
starts on 2026-12-20. S2 and S3 stand in for them. S1 and S2 overlap (several
shards name an issue in S1), so the samples are shown side by side and never
added.

| Platform | Sample | Bugs | A | B | C | Estimated catch rate (A + B) |
|---|---|---|---|---|---|---|
| Flutter | S1 | 16 | 10 | 3 | 3 | 81% |
| Flutter | S2 | 59 | 44 | 13 | 2 | 97% |
| Qt | S1 | 12 | 11 | 1 | 0 | 100% |
| Windows (WinUI) | S1 | 8 | 3 | 3 | 2 | 75% |
| Windows (WinUI) | S2 | 26 | 15 | 5 | 6 | 77% |
| Android (Compose) | S1 | 6 | 2 | 3 | 1 | 83%, too few to rate |
| iOS, iPadOS, macOS (SwiftUI) | S1 | 1 | 1 | 0 | 0 | too few to rate |
| Web (React, HTML, web component) | S1 | 9 | 5 | 4 | 0 | 100%, too few to rate |
| Cross-backend | S1 | 8 | 7 | 0 | 1 | 88%, too few to rate |
| Hosts, all platforms | S3 | 12 | 6 | 4 | 2 | 83%, too few to rate |
| GPUI | — | 0 | — | — | — | no history |

**How to read it.**

- The estimate supports the owner's target as *plausible*: across samples,
  roughly three quarters to nine tenths of recorded bugs are of a kind the
  fakes could catch. The largest class by far is "an authored property reached
  nothing", which UI92's B4 property ("no prop is silently lost") and a
  recording kit catch directly.
- **It is an upper estimate, for four reasons.** (1) The record skews towards
  bugs found by reading generated code and by Rust tests, which are the
  fake-shaped ones; device-only bugs are more often fixed inside a larger
  change and never titled. (2) "Could catch" assumes a vector existed. A fake
  catches nothing it is not asked about. (3) Flutter's B column leans on
  `flutter test` running real layout (decision O4). (4) Titles hide detail.
- **The platforms that matter most have the least data.** The SwiftUI and
  Compose emitters have one and zero `FIXED` shards. iOS and Android are where
  device testing costs most, and this history says almost nothing about them.
- **Windows is the one platform already below the line**, at 75–77%, and the
  reason is the one §5.3 gives: XAML markup cannot be run off Windows. Its
  escapes are the toolkit rejecting or mis-rendering markup.

So the starting position is: 80% looks reachable for Flutter, Qt and the web;
unproven and probably just short for Windows; unknown for Apple and Android;
and without history for GPUI. Brick 2 (§14) repeats this classification with
two readers and full issue text, and its table replaces this one.

## 11. CI

The rule from the owner: package-local checks and a reconciliation pass on
main, and **no new global job**.

### 11.1 Package-local

Every check in this spec is a line in some package's own BUILD. The build tool
already runs a package only when its files or its dependencies change.

| Check | Package | Runs when |
|---|---|---|
| Tier A vectors | `rust/mosaic-host-vectors` | a profile, the simulator, the corpus or a core changes |
| Profile replay and negative controls | `rust/mosaic-platform-profiles` | a profile or an observation changes |
| Mirror digest and shape | each `<lang>/mosaic-host-ports` | the contract or the mirror changes |
| Tier B vectors | each `<lang>/mosaic-kit-fake` and `mosaic-host-fake` | that language's kit, fake or the corpus changes |
| Import scan (F1, F2) and "no toolkit in the emitter" (F12) | each emitter crate, over its golden output and its own dependency list | the emitter changes |
| "No fake in the artifact" (F5) | each project-scaffold crate | the scaffold changes |
| "Only one crate names `gpui`" | `rust/mosaic-kit-gpui` | the adapter changes |
| Adapter suite | each `mosaic-kit-<toolkit>` | the adapter changes; in that platform's existing lane |

The corpus is a dependency of every runner, so a new vector reruns every
runner. That is the intent.

### 11.2 Toolchains

Tier B needs compilers. All of them are already installed by `ci.yml`, behind
flags the `detect` job sets from the changed paths.

| Toolchain | Already in CI | Where | New for tier B |
|---|---|---|---|
| Swift on Linux | yes: the `download.swift.org` Ubuntu 24.04 tarball, version 6.3.3 | `.github/workflows/ci.yml:2561`, `:4828` | nothing. The repo's 184 Swift packages already build with `swift test` |
| Kotlin and the JVM | yes | `ci.yml:1155`, `:5686` | nothing for a plain kit. The Compose runtime, if O3 picks it, comes from the existing Compose lane |
| .NET | yes | `ci.yml:5905` | nothing |
| Dart | yes, with Flutter | `ci.yml:3218`, `:5541` | nothing |
| C++ | yes | the `needs_cpp` flag, `ci.yml:157` | nothing |
| Node | yes | — | nothing |
| Rust | yes | — | nothing for tiers A and B, GPUI included. Only the GPUI adapter's own lane resolves `gpui` |

So tier B adds **packages**, not jobs and not toolchains. A new package under
`code/packages/swift/` already sets `needs_swift`. No library gains a
dependency: fakes depend only on their language's standard library and on the
repo's own test packages.

### 11.3 Reconciliation on main

One pass runs on pushes to `main` and on the schedule that already exists
(`ci.yml:64`: a full build every six hours, with macOS and Windows daily). It
is a step in that full build, a report, and never a pull-request gate.

| It reports | Why it cannot be package-local |
|---|---|
| vectors that ran on a fake but not on the matching real host, and the reverse | the two run in different lanes, hours apart |
| fake-versus-real differences against the ledger | needs both results |
| **catch rate and escape rate per platform** (§10.1), with reachable and unreachable escapes | reads issue labels and vector origins |
| closed `fake-escape` issues that no vector or ledger entry names (§10.2) | spans issues and packages |
| stale observations (§9.3) | depends on the runner image, not on any change |
| coverage of the corpus per backend and tier, with `not-live` counted | spans all packages |
| the counts the ratchets hold: adapter lines, `unverified` quirk rows, ledger entries | a drift across many small changes |

A finding from this pass becomes a GitHub issue, by CLAUDE.md rule 9.

### 11.4 Device runs: where and how often

Tier C is required (G2). It runs in the lanes that exist, so no global job is
added.

| When | What runs | Where | Aimed at |
|---|---|---|---|
| **Pull request**, path-gated | the adapter suite and the `realizable` vectors for the platform whose adapter, scaffold or host changed | the existing lanes: Android emulator, iOS simulator, macOS, Windows, Qt, Flutter (A3 §5); the GPUI leg (§8.5) | adapter mistakes; a fake that disagrees with its platform |
| **`main`, every six hours** | all `realizable` vectors on Linux-hosted targets (Qt, Flutter Linux, Compose desktop, Android emulator, GPUI software renderer) | the existing scheduled full build | drift between fake and real |
| **`main`, daily** | the same on macOS and Windows: SwiftUI on macOS, the iOS and iPadOS simulators, WinUI, GPUI with a real window | the existing daily cross-OS build | OS and toolkit version quirks, as runner images move |
| **Release gate** | whole-product flows, screenshots against baselines, startup and memory budgets, the packaged and signed artifact | the existing release scripts and gates (`code/scripts/mosaic-android-emulator-gate.sh`, `mosaic-ios-simulator-gate.sh`, `mosaic_release_state_gate.py`, `mosaic-release-launch.sh`; called from `ci.yml:4643`, `:6744`) | rendering, performance, store and signing |
| **Before a release, by a person** | a short checklist on physical hardware: at least one phone per mobile platform and one machine per GPU vendor for GPUI | not CI. The result is committed as an observation (§9.3) | real GPUs and drivers, real IME, real assistive technology |

How the unreachable classes of §5.5 are covered:

| Class | Covered by |
|---|---|
| Rendering pixels | release-gate screenshot baselines; daily on macOS and Windows |
| Real GPU and drivers | the physical checklist. CI runners have at most a software renderer, and this is a stated gap |
| OS-version quirks | the daily runs as images update; each new one becomes an observation and a quirk row, after which tiers A and B do catch it |
| Store and signing | the release gate, on the packaged artifact |
| Performance on hardware | release-gate budgets on emulators; the physical checklist for real numbers |

CI today runs emulators and simulators, not physical phones. Decision O14 asks
whether a device farm is wanted. Until then, "real device" in CI means an
emulator or simulator, and this spec says so wherever it matters.

## 12. The cost of the indirection in shipped apps

The owner's worry is fair: a wrapper around every view could slow every frame.
The answer differs for the kit, which is on the hot path, and the host ports,
which are not.

**Host ports** are called a few times per user action, around I/O that takes
microseconds to milliseconds. An interface call costs nanoseconds. Dynamic
dispatch is fine here and is not optimised.

**The kit** is called for every node on every rebuild. It must compile to the
same code as a direct toolkit call. Each language has a way.

| Language | How the choice is made at compile time | What the compiler then does |
|---|---|---|
| Swift | a generic parameter `K: MosaicKit`; the kit and the views are in one module, or the kit's methods are `@inlinable` | specialises the generic for the one concrete kit and inlines it |
| Kotlin | the kit is a parameter of a concrete final type in the release source set; the fake is in the test source set | R8 sees one implementation and devirtualises; `inline` functions for the small wrappers |
| C# | a generic `TKit` constrained to a struct that implements `IMosaicKit` | the JIT and NativeAOT generate specialised code for a struct type argument |
| Dart | one implementation in the release program | AOT type-flow analysis devirtualises a call with one target and tree-shakes the rest |
| C++ | a template parameter, or a `final` class chosen at link time | static dispatch |
| QML, XAML | the import or the control library named in the project | nothing to do: the generated markup names the real components |
| Rust (GPUI) | a generic `K: Kit`; the app's `main.rs` names `GpuiKit` | monomorphisation: the generic call becomes a direct call to the adapter, then inlines |
| JS/TS | the port object is built once | a call site that always sees one shape is inlined by the engine |

Three rules keep this true:

1. **The fake is not in the artifact** (F5). The release build has exactly one
   kit. A scan of the built artifact for the fake's type names is a
   package-local check with a negative control. For Rust the fake crate is a
   dev-dependency, so the release dependency list cannot contain it.
2. **It is measured, not assumed.** The pilot builds the same screen both ways
   and compares build time per frame and binary size using
   `mosaic-microbenchmark`. The exit bar is "within run-to-run noise", and the
   number is recorded.
3. **Known costs are stated.** In Swift, a kit node type of `AnyView` erases
   types and costs SwiftUI some diffing precision. Today's generated code
   already returns `AnyView` from `_mosaicButton` (`E/swiftui:4408`), so the
   pilot starts no worse. If the measurement shows a cost, the kit moves to
   associated opaque types per primitive. In GPUI the same question is whether
   `K::Node` can be a concrete element type or must be a boxed `AnyElement`;
   brick G4 measures it.

## 13. Capabilities: ports are scoped and handed over

CLAUDE.md rules 17 and 18 and VER00 §8.6.4 apply to fakes and adapters alike.

| Rule | In this design |
|---|---|
| Hosts receive capabilities and never acquire them | The composition root binds each port. `StateStore` is bound to one file and its sibling names. `RuntimeLibrary` is bound to the bundle. `Documents` yields only handles the user picked. Nothing reads `MOSAIC_APP_LIBRARY` or `MOSAIC_APP_STATE_PATH` in production (§3.14, #22284). |
| No default implementation | A port parameter has no default value. Omitting it is a compile error, not a silent native backend. This removes the `globalThis` default (A3 §9.2) and the `scheduleMicrotask` default (§3.11). |
| Smallest authority | Clipboard read and write are separate grants. A component that only announces gets `Announcer`, not the kit. |
| Attenuate before delegating | A port passed down can be narrowed, never widened. A dialog's subtree receives a `Navigation` narrowed to "close this dialog". |
| Handles are sealed | A document handle is an opaque value made by its port. Another port's handle, or a forged one, is refused (BR04 §5.2 does this for DOM nodes). |
| A toolkit's own reach is declared | GPUI's Linux platform can talk to portals, the secret service and notifications (§8.2). The adapter exposes only what a Mosaic port needs and declares the rest as held but unused, so a reviewer can see it. |
| The fake is not a loophole | A fake bound to nothing refuses everything. A test that needs a file binds one in-memory file. Tier B test programs declare no capabilities and run in the jail (UI92 R6). |
| Defence in depth (rule 19) | Three independent checks: the import scan (F1, F2, F12); the capability analyzer on each package; the artifact scan (F5). Each has a negative control. None is a proof, and the spec does not call their sum one. |

Test seams that today go through the environment become ports. The
conformance harnesses set `MOSAIC_APP_LIBRARY` to choose a library. Under this
design a test root binds `RuntimeLibrary` to the conformance library directly,
which also satisfies rule 20 (tests do not change the process environment).

## 14. Bricks

Each brick is small (S: a day or two; M: up to a week), lands on its own, and
has an exit test that fails before it and passes after. Every brick's exit
also includes its weakness matrix and its fault plan (rules F13 and F14),
each with a negative control; a brick without them is not done. Bricks 1–13 are the
pilot. Bricks named G are GPUI's.

| # | Brick | Size | Depends on | Exit test |
|---|---|---|---|---|
| 1 | **Vector format and Rust runner**: the schema of §9.1, a parser with budgets, and three vectors for the conformance counter app | S | — | the runner passes the three; a malformed vector is a typed error; a vector with no runner reports `not-live` |
| 2 | **Baseline, done properly**: repeat §10.3 with two readers and full issue text; propose the labels of §10.2 to the owner; write the reconciliation query | S | — | the table in §10.3 is replaced; the two readers' disagreement rate is stated; a sample `fake-escape` issue appears in the query's output |
| 3 | **Profiles v0**: `mosaic-platform-profiles` with lifecycle and back tables for `gpui-linux`, `ios-phone` and `android-phone`; every row `unverified` | S | 1 | a seeded-wrong profile fails at least one vector; the `unverified` count is printed |
| 4 | **Tier A1**: `mosaic-sim-host` drives the `MosaicApp` trait through a profile's lifecycle, with the `Lifecycle` and `StateStore` fault plans | M | 1, 3 | process death and restore mid-await, and a torn write, each have a vector that passes; each has a mutant core that fails it |
| 5 | **Two contracts**: `host-mosaic-state-store` and `host-mosaic-clock` in VER38's form, with Rust and Swift mirrors and the package-local digest check | S | — | editing the contract without the mirror fails that package's BUILD |
| 6 | **Roster entry and Rust kit for one primitive**: `HostButton` in the kernel roster; `rust/mosaic-kit` (the trait) and `rust/mosaic-kit-fake` with one operation | S | 1 | tier A2 mounts a button, presses it, and sees one dispatch; a disabled button dispatches nothing |
| G1 | **GPUI API check**: read `gpui` 0.3.0's source and correct every GPUI row in §3 and §8.3; measure what its accessibility exposes; review the lock file (§8.6) | S | O6 | this spec's GPUI rows cite source lines; the dependency review is committed |
| G2 | **`mosaic-emit-gpui` for `HostButton`, `Text`, `Row`, `Column`**, printing against the `Kit`; registered in `mosaic-compile` and `Backend::ALL` | M | 6 | golden output passes the F1 scan; the crate's dependency list has no `gpui*` (F12); the generated crate compiles against `RecordingKit` and passes the button vectors |
| G3 | **Conformance rows**: GPUI in every cross-emitter test, including the name-mismatch test when UI94 lands it | S | G2 | every cross-emitter test lists ten backends; removing GPUI's row fails |
| G4 | **`mosaic-kit-gpui` adapter**, outside the main workspace, pinned, for the four primitives; cost measurement (§12) | M | G1, G2 | the "only one crate names `gpui`" scan passes and has a negative control; `cargo build --workspace` resolves no `gpui`; the cost numbers are recorded |
| G5 | **GPUI tier C on macOS**: the generated app in a real window, running the `realizable` vectors and writing a transcript | M | G4 | fake and real agree on every `realizable` vector; profile rows it supports lose `unverified` |
| 7 | **Swift kit and fake**: `swift/mosaic-kit` (the protocol) and `swift/mosaic-kit-fake`, building with `swift test` on Linux | S | 6 | the package builds on the Linux lane; the recording kit round-trips the button vectors |
| 8 | **SwiftUI emitter prints against the kit for `HostButton`**, behind an option; the generated file for a button-only component imports no toolkit | M | 7 | the generated Swift compiles on Linux against the fake and passes the button vectors; the import scan passes, and fails on the old output |
| 9 | **SwiftUI adapter and tier C leg**: `mosaic-kit-swiftui` implements the one operation; the existing iOS simulator lane runs the same vectors and writes a transcript | M | 8 | fake and simulator agree on every `realizable` button vector; the transcript is committed |
| 10 | **Escape loop, exercised once**: take one real past bug per pilot platform, file it as a `fake-escape`, and close it by the rule of §10.2 | S | 5, 9, G5 | each has a vector with `origin escape #<n>` that fails without the fix; the reconciliation query shows none unmatched |
| 11 | **Reconciliation report** on main (§11.3), with catch and escape rates | S | 2, 9 | a deliberately unmatched vector and a deliberately unmatched escape both appear |
| 12 | **Cost report** for Swift and Rust (§12) | S | 9, G4 | numbers recorded; the bar for decision O10 is set from them |
| 13 | **Pilot report**: bugs found per tier, time per tier, what each fake missed, and a revised §10.3 | S | 10–12 | §5.5, §10.3 and §15 are revised from the results |
| G6 | **GPUI tier C on Linux with a software renderer** (§8.5) | S | G5 | it runs in the scheduled build, or the reason it cannot is recorded and the macOS leg stays the only one |
| G7 | **GPUI `HostInput`**: a text field in the adapter over GPUI's input handler, with the IME vectors | M | G4 | the composition vectors pass on the fake and on a real window; the adapter's size allowance is recorded |
| R1 | **Engine inventory**: for each crate in §8.7's table, what it covers, its third-party dependencies, and its gaps against the `Kit`; confirm GPUI's ideas from its source | S | G1 | a table checked into §8.7, and a dependency count per drawing path |
| R1b | **Bring each crate up to the bar before first use** (§8.7): one brick per crate, starting with `layout-ir`, `layout-flexbox`, `layout-to-paint`, `paint-instructions` and `raster3d-soft` | S each | R1 | the crate meets each item of §8.7's list, with a negative control for its fuzz target and its fault plan |
| R2 | **Stage E1**: `mosaic-kit-native` lays out and paints the four pilot primitives headless | M | R1b, G4 | layout vectors match the GPUI adapter's geometry |
| R3 | **Stage E2**: text through `text-flow` and a repo-owned glyph atlas | M | R2 | text vectors match |
| R4 | **Stage E3**: actions, key contexts and focus handles | M | R2 | focus and keyboard vectors match |
| R5 | **Stage E4 on macOS**: the scene drawn through the Metal paint VM | M | R3, R4 | pixel vectors match the software rasterizer; cost recorded |
| R6 | **Stage E5 on macOS**: our window; GPUI unlinked on macOS | M | R5 | escape rate on macOS no worse than with GPUI |
| 14 | **Remaining host contracts**: documents, scheduler, runtime library, lifecycle, navigation, environment | M | 5 | each has a Rust fake with its fault plan and at least one vector per fault |
| 15 | **Swift host off the Objective-C runtime**: the host template uses the ports and no `@objc` or `NSDictionary` | M | 14 | the Swift effect driver, now macOS-only, runs on Linux |
| 16 | **Kotlin leg**: kit, fake and Android profile; back handling added to the generated app because the back vector demands it | M | 13, O3 | the "dialog closes on back" vector passes in tiers A and B and on the emulator |
| 17 | **Lifecycle forwarded on every host** (the gap in §3.6) | M | 14 | the pause-then-kill vector passes on each host's fake |
| 18 | **C# leg**: code-behind and host against ports on plain .NET; the Rust structural check for XAML markup | M | 13 | code-behind vectors pass on Linux; a misspelt XAML attribute fails the structural check |
| 19 | **Dart leg** | M | 13, O4 | vectors pass in the chosen lane |
| 20 | **Qt leg**: host ports injected into the QML context; host logic off `Q*` types or onto the host core | M | 14 | the Qt lane runs the vectors with fake ports |
| 21 | **Web leg**: the kit over `DomPort` for the three web emitters (with BR04's bricks) | M | BR04 | vectors pass on the recording fake with no jsdom |
| 22 | **Widen primitives** leaf to root, one per brick, each with vectors on every leg that exists, GPUI included | S each | 13 | per primitive: fake and real agree |
| 23 | **Retire the service locators**: `NSClassFromString`, the static `stateDirectory`, the two environment variables in production | S each | 14, 15 | a scan finds none in generated output; the old path fails to compile |

### 14.1 The pilot: one button, on GPUI and then on iOS

**Recommendation: `HostButton`, in two legs under one pilot. GPUI first
(bricks 1–6, G1–G5), then iOS with Swift on Linux (bricks 7–9). The pilot is
not passed until both legs are done and brick 13 is written.**

The earlier draft of this spec put iOS alone first and GPUI second. The
owner's direction to add GPUI, and the 80% goal, change the order but not the
pair.

Why GPUI goes first:

- **It is now a required backend with no code.** Every line written for it is
  new, so writing it against the ports costs nothing extra. Writing it the old
  way would create a tenth migration.
- **Its kit is the shared foundation.** The Rust `Kit` trait and
  `RecordingKit` are tier A's own tree type (§5.3). Every later leg needs
  them. Building them for GPUI builds them for everyone.
- **It needs no toolchain** beyond Rust, so the vector format, the profiles,
  the escape loop and the reconciliation report can all be proved without
  waiting on any other language.
- **Its fake-versus-real check can run on hosted runners**, with no device
  (§8.5).

Why GPUI alone is not enough, and iOS is the second leg:

- **GPUI is the easy case.** Fake and generated code share a language. It
  proves the machinery, not the hard claim.
- **iOS is the owner's own example** ("simulate the presence of iOS on a linux
  machine") and the platform with the least history (§10.3) and the dearest
  device time. iOS runs only on macOS runners with a simulator (A3 §5), and
  the Swift host driver is fenced to macOS
  (`tests/swift_effect_completion.rs:8`).
- **It is the hardest honest test of F1.** No SwiftUI type exists on Linux, so
  if the generated view compiles there, the wrapper really hides everything.
- **The toolchain is already there.** Swift on Linux is in CI and builds 184
  packages (§11.2).
- **The emitter is the closest to a kit.** The generated file already wraps
  primitives in `_mosaicButton` and `_mosaicText` (`E/swiftui:4403`, `:4408`).
  Brick 8 promotes one helper to a protocol method.

Why one button: it has props, a disabled state, an accessible name, focus and
one event. That exercises tree, input, accessibility and dispatch with a
handful of vectors. It is also UI92 D6's slice (decision O1).

If only one leg may be called "the pilot", it is GPUI, because the other
depends on what it builds. But the 80% question is answered only by iOS.

### 14.2 What would make the pilot fail

| Outcome | Then |
|---|---|
| Generic kit code costs measurable frame time and the fixes of §12 do not remove it | fall back to UI92 D3 option (b), generated data interpreted by a fixed renderer, for that backend only |
| The fake and the real platform disagree in ways the ledger cannot honestly hold | keep tier A for that platform and drop its tier B |
| `gpui` cannot be confined as §8.6 describes (the workspace split fails, or the review finds a licence or build-script problem) | GPUI stays at tier B, generated and tested against the fake, and the real adapter waits for decision O12 |
| After six months of recorded bugs, a platform's catch rate is under 80% and its reachable escapes are not falling | the fakes for that platform are not earning their cost. Review whether to invest in them or to move that platform's testing weight back to tier C |

## 15. Open decisions for the owner

| # | Decision | Options | Recommendation |
|---|---|---|---|
| O1 | **The pilot** | (a) `HostButton` on GPUI, then iOS with Swift on Linux (§14.1); (b) iOS alone; (c) UI92 D6 as written: web and XAML; (d) Android first | **(a)**, with the web leg of D6 kept because `DomPort` exists. XAML moves later: its markup cannot run off Windows, and §10.3 already shows it weakest. This amends UI92 D6. |
| O2 | **How the `Kit` contract is declared** | (a) the kernel roster as data plus an ordinary Warrant contract now; (b) wait for a `ui` capability category (VER00 §6.3) and declare it as a host port | **(a)**, with the gap recorded. Waiting blocks every brick after 6. |
| O3 | **Compose: is generated code still `@Composable`?** | (a) yes; tier B runs it on the Compose runtime with a recording `Applier`; (b) no; a plain generic kit whose Compose adapter returns composable lambdas | **(a)**. It keeps recomposition and `remember` semantics under test, and the runtime is a plain JVM library the Compose lane already resolves. Confirm in brick 16 that it adds no dependency to any library package; if it does, take (b). |
| O4 | **Flutter's tier B** | (a) `flutter test` with fake ports (exists, needs the Flutter SDK, tests the real framework and real layout); (b) a pure-Dart recording kit (faster, no SDK, tests less) | **(a)** first. §10.3's Flutter estimate depends on it. Add (b) only if the lane's time becomes a problem. |
| O5 | **Host logic: once in Rust, or per language** (UI92 D4, restated because this spec leans on it) | (a) one Rust `mosaic-host-core`; (b) per-language hosts held together by the vectors | **(a)**. Then tier A tests the code that ships, and tier B shrinks to views and thin adapters. GPUI needs (a) regardless: its host is Rust. |
| O6 | **`gpui` as a dependency** (583 packages resolved, §8.2) | (a) allow it in exactly one adapter crate, outside the main workspace, pinned and reviewed (§8.6); (b) vendor it (O12); (c) emit GPUI code and test it against the fake only, with no real adapter in the repository | **(a)**. The owner asked for the backend, and a backend with no real host cannot be checked against reality. The confinement keeps every other crate free of it. |
| O7 | **Where observations come from** | (a) recorded by the tier-C lanes and committed by a person; (b) committed automatically by a bot from `main` | **(a)**. An automatic commit of "what the platform did" would let a platform regression rewrite the fake unreviewed. |
| O8 | **How much to model text input** | (a) the event vocabulary of §5.2 only; (b) also a model of each platform's autocorrect and IME behaviour | **(a)**. The model in (b) would be the largest unverifiable part of any fake. Real IME stays in tier C and in the ledger. |
| O9 | **The escape labels and the closing rule** (§10.2) | (a) the four label families and "no close without a vector or a ledger entry"; (b) track escapes in vector `origin` fields only, with no labels | **(a)**. Labels make the rate visible to anyone reading the issue list, and the closing rule is what makes the fakes improve. |
| O10 | **The cost bar** (§12) | "within run-to-run noise" on frame build time and binary size; or a fixed percentage | noise, with the measured numbers recorded in brick 12, then a fixed bar set from them. |
| O11 | **Missing behaviours the profiles will report on day one** (no back handling, no lifecycle forwarding, safe areas only in Flutter, clipboard on one host) | (a) file each as an issue now; (b) let the vectors surface them brick by brick | **(a)**. They are findings of §3 and do not need a fake to be true. |
| O12 | **GPUI: pin or vendor, and the version policy** | (a) pin exact versions with a committed lock file; upgrade deliberately, at most once per GPUI release, each upgrade rerunning the adapter suite and re-recording observations; (b) vendor the sources into the repository; (c) track the newest release automatically | **(a)**. `gpui` is pre-1.0 (0.2.2 to 0.3.0 took over a year and split the platform code into new crates), so (c) would break often, and (b) puts several hundred third-party crates under the repository's own review rules. |
| O13 | **Does GPUI replace a desktop backend, such as Qt?** | (a) no: GPUI is added beside the others; (b) GPUI replaces Qt on Linux; (c) decide after parity is measured | **(c), starting from (a)**. GPUI has no stock text field and accessibility of unknown depth (§8.3), and Qt has the best record in §10.3. Revisit when GPUI passes every vector Qt passes and its accessibility is measured. |
| O14 | **Physical devices** | (a) emulators and simulators in CI, plus a short manual checklist on hardware before a release (§11.4); (b) a device farm, hosted or owned | **(a)** now. Revisit if unreachable escapes of the "real GPU" or "real IME" kind appear in the rate. |
| O15 | **The 80% bar itself** | (a) per platform, rolling, as §10.1; (b) one number across all platforms | **(a)**. One number would let Flutter and Qt hide iOS and Windows. |
| O16 | **Our own engine after GPUI** (§8.7) | (a) start with the GPUI adapter as the reference, then replace it piece by piece with `mosaic-kit-native` built from the repository's own layout, paint, text and window crates, retiring GPUI per platform; (b) skip GPUI and build our engine directly; (c) keep GPUI for good | **(a)**. GPUI gives a working backend now and an oracle to test our engine against; (b) has no reference to compare with; (c) keeps 583 packages for good. Our own engine is the goal; adopt GPUI's ideas, not its code, by default; each in-repo crate the engine uses is brought up to the VER bar first (brick R1b) |

## 16. What this does not claim

- **It does not claim a fake platform is the platform.** §5.5 lists what the
  fakes cannot see. Rendering, real GPUs, real input methods, real assistive
  technology, toolkit regressions and adapter mistakes are found only in tier
  C, which is why tier C is required.
- **It does not claim 80% has been reached, or will be.** §10.3 is a rough
  first estimate from titles, by one reader, of a record that under-counts
  device bugs. The real number comes from recorded escapes, and there are none
  yet.
- **It does not claim the contract is generated today.** Warrant cannot parse
  a host port yet, and no emitter exists for Swift, Kotlin, C#, Dart, C++ or
  Rust (§6.2). Mirrors with a drift check come first.
- **It does not claim the inventory is complete.** §3 samples one line per
  kind of call from files of 9,000 to 29,000 lines. The "verified absent"
  statements cover the files and patterns they name, and nothing else. Nothing
  was compiled or run.
- **It does not claim to have verified GPUI's API.** The GPUI rows in §3 and
  §8.3 come from its documentation. The registry facts in §8.2 were read on
  2026-12-26; the system libraries are inferred from crate names; nothing was
  built. Whether a headless GPUI run works in CI on Linux is untested (§8.5).
- **It does not claim XAML or QML markup can be tested off its toolkit.** Tier
  A and a structural check cover them. The real compilers stay in their lanes.
- **It does not claim CI uses physical devices.** It uses emulators and
  simulators (§11.4).
- **It does not remove any CI lane or any working code.** Each backend moves
  behind its ports one primitive at a time, and every product keeps running
  from `main` throughout.
