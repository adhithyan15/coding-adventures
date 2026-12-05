---
title: One UI language, nine hosts
date: 2026-12-14
excerpt: Mosaic compiles one component description to nine host targets. Here is which nine, what "native" was decided to mean, the three apps built on it, and the places where hosts disagreed with each other.
---

# One UI language, nine hosts

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

Mosaic is a small declarative language for describing a user interface. You write one component description, a compiler emits source code for a host, and a shared Rust core supplies the behaviour. This post covers what the nine hosts are (the number is less obvious than it sounds), the decision about what "native" means, the three apps built on it, and some of the places where hosts disagreed. Counts are as of `aa4440111d` on `main`.

## Status first

Using the vocabulary from our portfolio spec (PF00 §2.1):

- **Mosaic itself: Ready.** It works end to end and is tested in CI, but it is not packaged or published anywhere.
- **Trestle (the task app): Live.** It has 21 GitHub releases, `task-app-v0.1.0` (2026-08-31) to `task-app-v0.5.15` (2026-10-29), and a continuously deployed web build.
- **Engram (spaced-repetition cards): Live.** It has a deployed web build and four releases. Three are Mosaic builds: `engram-v0.3.0`, `v0.3.1` and `v0.4.0` (2026-09-01 to 2026-09-03). The first, `engram-v0.2.0` (2026-03-25), predates Mosaic and came from the earlier TypeScript app (PR #292).
- **Journal: Live as a web page only.** `deploy-journal.yml` publishes it, and the releases listing below shows no `journal-v*` tag. A `release-journal.yml` exists but has not produced one.
- **Not done:** the latest Trestle and Engram release notes say their macOS and Windows builds are unsigned, and Trestle's Linux archives are portable bundles, not signed packages. Signing is tracked in issue #13977 because it needs credentials the repository does not hold (`code/programs/mosaic/task-app/README.md`). No iOS or Android build is released.

Release counts come from the last command in "Check it yourself". The three web pages answered HTTP 200 when we requested `https://adhithyan15.github.io/coding-adventures/{task-app,journal,engram}/` on 2026-12-03.

## The language

The design is `code/specs/UI00-mosaic.md` (PR #498, merged 2026-04-04). A `.mosaic` file declares a component tree with named, typed slots. It is never interpreted at runtime. A compiler emits readable, checked-in code for the target, using the same ".tokens and .grammar, then a compiler" pattern as the rest of the repository. The PR lists a closed grammar and no `eval` among its design decisions.

The language later split into three files per component: `.mil` (interface, the slots and events), `.mll` (layout) and `.msl` (style). The component library lives in `code/packages/mosaic/` as `mosaic-pkg-*` packages (24 directories, including two `mosaic-std-*` packages).

The backends were kept small. PRs #3619 and #3700 split a kernel of primitives from "userland" components. #3700 rewrote the WinUI backend spec around a 15-primitive kernel (`Box`, `Row`, `Column`, `Text`, `HostInput`, `HostButton`, `HostScroll` and so on), with a data grid becoming a package. The kernel has since grown: PR #4136 (the `HostTable` family, with an accessibility and RTL contract per backend) planned a growth from 21 to 27 primitives. On current `main`, `KERNEL_PRIMITIVES` in `code/packages/rust/mosaic-package-resolver/src/lib.rs` lists 35 tags, counting `Else`, which the resolver treats as a tag of its own.

## Which nine?

Checked against the code, there are two defensible lists of nine that differ by one entry.

1. **The package builder's list.** `Backend::ALL` in `code/packages/rust/mosaic-package-artifact-builder/src/lib.rs` is an array of nine: React, Electron, SwiftUI, Qt, WebComponent, HTML, XAML, Flutter, Compose. Electron is not a separate emitter. Its component artifacts reuse React's `.tsx` and the project shell adds Electron main and preload files.
2. **The emitter crates.** `git ls-tree --name-only origin/main code/packages/rust/ | grep mosaic-emit-` gives nine crates: compose, flutter, html, paint, qt, react, swiftui, webcomponent, xaml. Paint turns a component into PNG bytes through the Paint VM. It has no `Backend::ALL` entry.

`mosaic-compile`'s pipeline mode takes the second set. Its backend check is derived from `Backend::ALL` minus Electron, plus the literal `"paint"` (`code/packages/rust/mosaic-compile/src/main.rs`). So there are ten distinct target names across the two lists. The "nine" in PR #20592 (the gallery) is list 1. The "nine" in the task app's own completion spec is list 2.

Three of list 2 do not ship. Trestle's README is explicit that its static HTML snapshot, Web Components parity bundle and Paint goldens are CI-only. They add no release artifact, and "the Paint snapshots do not claim a Paint host or interaction support". Two of those, HTML and Paint, are snapshots rather than hosts. That leaves six targets that ship in Trestle's releases: React (web), Qt, Flutter, Compose Desktop, SwiftUI on macOS and WinUI/XAML.

One more qualifier: `compose` began as Compose Desktop, and the completion spec still says "Android has no Mosaic backend on `main`". That is out of date. Under UI89 (`code/specs/UI89-mobile-targets.md`) the Compose build also writes an Android project: CI builds a Trestle debug APK (`ci.yml`) and runs Engram on an x86_64 emulator (`engram-app/README.md`). iOS builds launch on iPhone and iPad simulators (PRs #16035, #16041, #16144). Neither mobile platform has a signed device build or a release artifact.

The #20592 gallery shows this concretely. It renders `mosaic-pkg-card` source beside the output of the real `mosaic-compile pkg` for all nine package backends. The generator exits non-zero if any backend yields no source, and the deploy workflow asserts nine panes in the built site. Live previews exist for html and webcomponent only.

## What "native" was decided to mean

On 2026-05-31, PR #4671 amended the platform review (UI33-S2, #4666) with words worth quoting in full, since they shaped the project: "I am not trying to build pixel-perfect UI in every platform. I am trying to native UI for each platform."

The consequences it spelled out were concrete. It dropped the idea of using one adopted cross-platform stack (Compose Multiplatform for mobile) because that renders Material widgets on iOS. It named five tier-1 native-widget emitters (React DOM, SwiftUI, Jetpack Compose, WinUI XAML, HTML) and put Flutter and Qt in "tier 2".

Reality has since moved past that table. Qt and Flutter are not second-class in the shipped product: Trestle's CI gates both, along with Compose Desktop and SwiftUI on macOS, under a strict `native-complete` profile with zero degradations, and launches the installed app without an injected runtime path (`task-app/README.md`). The tier table was a plan, and the product's gates describe what exists.

## The shared core

The behaviour does not live in the generated UI. `mosaic-app-runtime` defines a `MosaicApp` trait. An app implements it once in Rust, and generated hosts send semantic events and receive revisioned props. The runtime rejects a second startup and duplicate, stale or skipped event sequence numbers. It reaches hosts two ways: `mosaic-app-capi`, a C ABI that Swift, Kotlin/JNI, Dart FFI, C# and Qt/C++ bindings use, and `mosaic-app-wasm` for the browser. `mosaic-app-conformance` is a fixture app that host bindings execute against the real ABI, so a passing Trestle launch cannot mask a broken binding.

## What was hard

**Gates that asserted text, not behaviour.** PR #13926 opens: `mosaic-emit-react` had 215 passing tests and none of them built the project it emitted. A Vite config with no `base` passed every test and shipped in `engram-v0.3.0` as a bundle that only worked at the root of a domain. The gate serves the built bundle from a nested path, derives what to fetch from `index.html`, and scans built JavaScript for root-absolute literals that name files in the bundle. Serving alone cannot catch a request for `/engram_engine.wasm` when the file is also present at the relative path. It rejects the published v0.3.0 bundle, and accepts v0.3.1. Then PR #14484 ran the same verifier against Trestle for the first time and it failed: `boot()` fetched `/task_engine.wasm` from an absolute path. It was fixed in the same PR that began deploying Trestle.

**A deploy that reported success and served 404.** The header of `deploy-journal.yml` records that the earlier Journal workflow published a Pages artifact on a site built from the `gh-pages` branch, so `/journal/` "was never served ... while every run reported success."

**One layout vocabulary, four host surprises.** `HostNavigationSplit` is a window-shell container. PR #18458 recorded what happens when it sits inside a vertical `HostScroll`: Compose throws `Size(984 x 2147483647) is out of range`, and SwiftUI's `NavigationSplitView` measured 0 points tall in a probe, against 776 without the scroll view. Every package gate was green: no CI test opened that view. In Qt, binding a layout to its parent spreads spare room between children instead of packing them at the start (lesson `a-qt-layout-given-spare-room-with-no-growing-child-spreads-it`, PR #18481). In SwiftUI, a hidden `keyboardShortcut` button did not fire while a `TextEditor` was first responder, and the repair used `onKeyPress`. Both were found by driving a real editor from a small `swiftc` probe program, not by review (lesson `a-hidden-swiftui-keyboardshortcut-button-does-not-fire-while-a-texteditor-is`, PR #17798).

**Names.** An emitted Qt component named `Button` collides with `QtQuick.Controls.Button`, and the imported module wins over the same-directory file. A consumer gets the platform button and an error like `Cannot assign to non-existent property "variant"`, or, if only shared properties are set, the wrong widget with no error (lesson `mosaic-qt-output-component-names-collide-with-qtquick-controls-and-the-module`, verified there on Qt 6.8.1). The lesson says not to rename the Qt type to `MosaicButton`: the MIL component name is the cross-backend contract that all the other emitters use verbatim. The consumer must use a namespaced import instead. A subtler one: a layout expression comparing a kebab-case slot (`item[0] == selected-outline-key`) passed every compile stage, then Swift and Kotlin read `selected - outline - key` as subtraction (lesson `a-mosaic-layout-expression-comparing-a-kebab-case-slot-compiles-to-subtraction`, PR #15962).

**A hand-written override that broke the build.** Engram's README records that its Flutter host once overrode the generated one with a 730-line hand-written binding. It defined `load()` but not `loadRequired()`, so `flutter analyze` failed on the emitted project. Nothing caught it because Engram was not in that lane's acceptance set.

## Measuring where each host stands

PR #13971 (2026-09-02) did something simple: it counted. Reading `ci.yml`, the release workflow and every emitter crate for task-app references, it found six backends gated and shipped, and three (html, webcomponent, paint) with zero coverage. Earlier work on portable input labels had touched the html and webcomponent emitters but drove them from emitter-local fixtures, so they read as covered without ever running the app.

By the README on `main` today, all nine have task-app-level coverage: HTML has a structural snapshot gate, Web Components a real-engine interactive parity gate, and Paint reviewed light/dark PNG goldens (issue #16151). The same README keeps a ratchet of known style drops per backend and calls it explicit debt, not a claim of visual completeness. The ceilings in `STYLE_DROP_BASELINES` (`code/scripts/taskapp_native_control_contract.py`) sum to 29 XAML, 57 SwiftUI, 40 Compose, 77 Qt and 69 Flutter drops on current `main`. A new property or an increase fails CI. The README's own Qt figure, 81, predates later fixes.

## What is not done

- The Qt host does not scroll in Engram (README: "its emitter does not bound the `ScrollView`").
- Journal's README lists the desktop SwiftUI launch and the Flutter and XAML lanes as "Not yet".
- The current Trestle and Engram desktop builds are unsigned, and the iOS and Android builds run only in CI.
- The `mosaic-compile` README still describes four backends. It is stale, and the code is the source of truth.
- Most of the correctness evidence is CI launches and golden files. None of it is a machine-checked proof.

## Check it yourself

```sh
git ls-tree --name-only origin/main code/packages/rust/ | grep mosaic-emit-
grep -n "pub const ALL" -A 12 code/packages/rust/mosaic-package-artifact-builder/src/lib.rs
gh api "repos/adhithyan15/coding-adventures/releases?per_page=100" --paginate \
  --jq '.[].tag_name' | grep -E '^(task-app|engram|journal)'
```

The first two commands give the two lists of nine. The third lists the releases for the three apps. If a claim here does not trace to a PR, a path or one of these commands, please treat it as unverified.
