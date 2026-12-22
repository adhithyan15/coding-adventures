# Changelog

## [Unreleased]

- `host/web/package.json` pins `jsdom` 31.1.0 (was 25.0.1). Advisory
  GHSA-wp8c-jm64-5g84 (high: denial of service through incorrect
  low-surrogate pairing) covers parse5 7.0.0 - 8.1.0, and jsdom 25.0.1
  depends on `parse5 ^7.1.2`, so the html and webcomponent backends'
  `npm audit --audit-level=high` step failed with no change to this package.
  31.1.0 is the oldest jsdom that requires the fixed `parse5 ^8.1.1`; jsdom
  27.0.1 to 31.0.1 accept vulnerable 8.0.x/8.1.0 releases and would pass only
  because this package has no lockfile. `engines.node` follows jsdom's own
  range, `^22.22.2 || ^24.15.0 || >=26.0.0`; CI uses Node 22.23.5.
- `scripts/build-all.sh` and `scripts/build-all.ps1` ask `mosaic-compile backends` for their build matrix instead of keeping a copy, and the package test checks they do (it used to check each hand-copied name).
- The web interaction test types with `input` events on both web backends. The
  Web Component's text fields used to dispatch `onChange` on `change` (blur);
  they now dispatch per keystroke, as HTML's always did, and keep focus.
- The Flutter live test runs in a 1024x700 window. It had been enlarged to
  1800x2400 to get past overflowing rows: the toolbar overflowed by 173 px at
  1400 wide, and at 1024 the page-actions row by 159 px and library-actions by
  0.4 px. The emitter has since lowered the address field's and the content
  surface's `flex-grow` to `Expanded`, and the two button rows now set
  `flex-wrap: wrap` (light and dark styles), lowered to `Wrap`. The whole run
  (bookmarks, page info, zoom, source, history, scroll, hover, link) passes
  at 1024x700 and 1400x960 with no overflow. At an ordinary size again, the
  test's own "any RenderFlex overflow fails" check guards the layout.

- `scripts/build-all.sh` always runs `flutter create` before
  `flutter build`. It used to skip it whenever `macos/` existed. Since
  #16588 the generated project ships `macos/Runner/*.entitlements`, so the
  directory always existed. The runner then had no Xcode project, and
  `flutter build macos` failed with "No macOS desktop project configured".
  `flutter create` only adds missing files, so it keeps those entitlements.

- The Flutter host now exposes `effectHandler`, `deferEffect` and
  `completeEffect`. Every generated Flutter project installs Mosaic's platform
  library (UI87 §7.7), which reads those three members, and this host replaces
  the generated one, so `flutter analyze lib` failed on all four uses.
  Venture's shared session answers its own effects in the native library and
  no Await effect reaches Dart. So the host behaves like the generated host
  with no runtime: the handler is stored and never called, `deferEffect` is
  false, and `completeEffect` is null.

- Fix the Flutter live-shell acceptance test, which could not pass: it looked
  up the generated `ElevatedButton`s as `ButtonStyleButton`, which
  `find.byType` never matches because it compares exact runtime types, and
  its 1400x960 test surface overflowed the grown chrome (173 px across the
  toolbar row; 107 px, and still 203 px at 1200 tall, down the column as
  panels opened). It now finds
  `ElevatedButton` and uses an 1800x2400 surface, tall enough for every
  panel the test opens above the fixed 1024x640 content surface. The Flutter test step now
  runs with `RUST_BACKTRACE=1`, so a native-bridge panic reports where it
  happened.

- The WinUI host now copies all of the core's chrome props onto the generated
  component. `ApplyResponse` had never mapped `zoom-label`, the three
  `zoom-*-disabled` flags, `print-page-disabled`, `share-page-disabled` or the
  six `page-info-*` props, so the Zoom Reset button's label stayed empty and
  the acceptance's page-zoom check always failed although the core had zoomed
  ("Zoom: 125%"). A failed zoom check also now reports the label it saw,
  whether Zoom In was enabled and invoked, the status text and the last chrome
  event's bridge outcome.

- Add a shared browsable bookmark catalog with durable count, selected title
  and canonical address, wraparound traversal, and ordinary navigation across
  every generated host.

- Add a shared Copy Source control that sends the exact retained response
  through the existing clipboard effect, keeps the source panel open, and
  reports one core-owned success status across generated hosts.
- Render the core-owned View Source snapshot in one shared closable Mosaic
  panel across every generated host while preserving typed auxiliary effects.

- Render the core-owned Page Information snapshot in one shared closable Mosaic
  panel across every generated host while preserving typed presenter effects.

- Centralize generated Mosaic event decoding and native bridge response JSON
  in browser core so macOS, Windows, and Cairo share one protocol.

- Centralize page-composition scale in browser core and add shared 50%-200%
  Zoom Out, Reset, and Zoom In controls with retained reflow across every host.

- Add a shared Page Information transaction that snapshots retained response
  identity and resource diagnostics into one typed presenter seam across every
  generated host.

- Add a shared Share Page transaction using the retained page identity and one
  typed share presenter seam across every generated host.

- Add a shared Print Page transaction using the retained page identity and one
  typed print presenter seam across every generated host.

- Audit generated web acceptance dependencies through pinned npm 11 so every
  host uses the supported bulk advisory endpoint with the same severity gate,
  including bounded retries for transient registry maintenance.

- Add a shared Save Page transaction using the committed page URL and the
  existing typed download presenter seam across every generated host.

- Add a shared Open in New Window transaction using the committed history URL,
  a `_blank` GET request with `noopener`, and the existing typed browsing-context
  presenter seam across every generated host.

- Add a shared Copy Address transaction using the committed history URL, one
  typed clipboard-write effect, and native clipboard presenters across every
  generated desktop host.

- Match visible phrases across inline formatting boundaries as one shared find
  result, while preserving text-node edge spaces and painting every contributing
  fragment without crossing block or fixed-position scopes.

- Give the shared find bar a retained open/closed lifecycle, conditionally
  render it from Mosaic, and make Close Find remove both highlights and chrome
  consistently across every generated host.

- Add a shared find-in-page transaction with bounded visible-text matching,
  active-result wrap and reveal, paint highlights, diagnostics, and one
  Mosaic-authored query/next/previous/close contract across every host.

- Add shared access-key candidate normalization, conflict diagnostics, modal
  containment, focus/activation policy, and semantic native host forwarding.

- Extend existing host-neutral Tab forwarding to image-map areas, authored
  generic `tabindex`, and contenteditable surfaces without adding generated
  host focus policy.

- Forward Tab and Shift+Tab from every native surface into shared sequential
  page focus, including link/disclosure activation and focus presentation.

- Add client-side image-map interaction through shared scaled shape geometry,
  accessibility keys, and existing link target/download mediation; all native
  and web content surfaces inherit the behavior from their pointer seam.

- Add shared link/form browsing-context and download mediation, preserving
  current-session transactions while forwarding bounded effects through every
  native generated-host bridge.

- Add cross-host Back/Forward acceptance for entry-identity-based form and
  scroll restoration across repeated URLs and same-document fragments.

- Add cross-host form-group acceptance for disabled-fieldset inheritance, the
  first-legend exception, and explicit/implicit label pointer activation.

- Resolve Qt's offscreen-only generic system font by style hint before QML
  initialization, eliminating the macOS family-alias diagnostic without
  changing generated QML or overriding host-selected fonts.

- Add deterministic live output, meter, and progress acceptance, including
  shared reset/reflow semantics and every native host projection ABI.

- Add deterministic datalist acceptance for bounded value/label filtering,
  typed normalization, keyboard commits, and shared native picker ABI seams.

- Add cross-host acceptance for shared dirty/default form state, grouped and
  privacy-gated autofill, deterministic input/change ordering, Back/Forward
  restoration, and deferred custom-element restore callbacks.

- Add deterministic acceptance for shared scripted form lifecycle dispatch,
  including `requestSubmit`, cancelable defaults, validation modes, mutable
  form data, and navigation-after-handler ordering across every host seam.

- Add deterministic acceptance for the shared form-associated custom-element
  internals contract consumed by every generated host.

- Add document-ordered image-submit coordinates, live Unicode `dirname`
  direction fields, and common pointer, keyboard, and accessibility activation
  through the shared form planner.

- Add path-free file picker requests/results, reusable file-list state,
  accept/multiple filtering, reset semantics, and deterministic bounded
  multipart/form-data requests through the shared control pipeline.

- Add canonical date/month/week/time/datetime-local and simple-color values,
  shared temporal min/max/step diagnostics and semantic stepping,
  accessibility value text/actions, retained-session acceptance, and
  successful-control serialization across the existing host event seams.

- Add shared advanced choice/range semantics: multi-select range and toggle,
  disabled option/optgroup filtering, checkbox indeterminate state, wrapping
  radio-group arrows, normalized slider stepping, reusable accessibility
  state/actions, and live successful-control serialization.

- Add shared typed input value semantics: live Unicode `maxlength`, email/URL
  and numeric validity, aligned min/max/step number changes, number-selection
  restrictions, reusable accessibility state, and deterministic submission
  and retained-session acceptance.

- Add generated-Unicode grapheme and shared word navigation, bounded undo/redo
  transactions, plain/HTML clipboard negotiation, click-count selection, drag
  autoscroll, and typed accessibility editing actions. SwiftUI, WinUI, Qt,
  Flutter, and Compose route platform editing shortcuts through the same
  semantic key seam.
- Fixed: `flutter analyze lib` was failing the Flutter host build over an
  `unnecessary_import` on `dart:typed_data` in `mosaic_host.dart` -- its only
  use, `Uint8List`, is already re-exported transitively by
  `package:flutter/services.dart`. `flutter analyze lib` has no severity
  flags, so any reported issue, including this info-level one, failed the
  step. Removed the redundant import.
- Project retained editor state into backend-neutral caret, selection,
  composition, validation, viewport-scroll, and IME candidate geometry.
- Add scalar-safe pointer drag selection, explicit clipboard transfers with
  password secrecy, and deterministic host-driven caret blink timing.
- Keep the Flutter host's frame renderer private, matching its private return
  type and allowing generated Flutter projects to pass analysis.

## [0.9.1] - 2026-08-31

### Release automation

- Publish immutable GitHub prereleases from fully populated drafts so every
  generated project, native bridge, and checksum is attached before release.
- Provision Cairo consistently for portable tests, generated backend emission,
  and the Linux bridge build.

## [0.9.0] - 2026-08-31

### Computed box and flow values

- Added reusable percentage and font-relative length computation, auto margins,
  min/max sizing, border-box behavior, independent border paint, text
  alignment, and white-space flow with shared cross-host visual geometry.

### Imported and element-authored CSS convergence

- Added inline style attributes, inherited custom properties, `var()` value
  resolution, four-side spacing shorthands, attribute/structural selectors,
  and viewport-aware media evaluation to the shared computed-style boundary.
- Added append-only `@import` scheduling with newly discovered completion
  effects, depth-first cascade ordering, navigation-safe stable ordinals, and
  ancestor-cycle diagnostics; the shared real-page corpus exercises the full
  path across available hosts.

### External stylesheets and computed cascade

- Added typed stylesheet requests to the shared subresource lifecycle with
  ordered blocking, media/failure fallback, navigation cancellation, and
  retained-page restyle.
- Added grammar-validated author/UA computed styles and external-CSS real-page
  acceptance shared by Cairo, Metal, Direct2D, and generated host gates.

### Asynchronous subresource lifecycle

- Added document-first image scheduling with deterministic requests,
  cancellation effects, stale-result rejection, retained resource state, and
  incremental repaint across shared browser and available native host seams.
- Extended the real-page fixture with pending-frame and reverse-completion
  acceptance while preserving failure fallback and final visual baselines.

### Generated Unicode text conformance

- Promoted shared text flow from handwritten browser heuristics to generated
  UAX #9/#14/#29 data while preserving the host-neutral analyzer contract.
- Added bidi isolate/embedding controls, the Unicode 17 full line-break state
  machine, Thai/Lao/Khmer dictionary wrapping, diagnostics, and real-page
  acceptance shared by every available host.

### Foundations

#### Fixed

- Isolate the branch-protection `CI gate` to pull-request workflows so push CI
  cannot auto-complete Venture changes before required macOS and Windows
  acceptance builds finish.
- Keep the authoritative POSIX `BUILD` wrapper compatible with the repository
  build tool's `/bin/sh` executor instead of requiring Bash `pipefail` syntax.

#### Added

- Add deterministic real-page visual acceptance through a reusable fixture
  package with exact layout/link geometry, full and structural RGBA captures,
  PNG diagnostics, and initial/image/scrolled viewport states. Production
  Cairo, Metal, and Direct2D adapter tests consume the same resource router.
- Render decoded page images in the Metal host with reusable affine, clip,
  opacity, nearest-neighbor scaling, and source-over composition behavior.
- Add host-neutral View Source across the generated backend matrix. The core
  projects retained response text into escaped synthetic preformatted HTML and
  native adapters forward one reusable auxiliary-document window effect
  without refetching or toolkit-specific source parsing.

- Add the shared Mosaic bookmark control and event contract across all nine
  generated backends, including disabled-state suppression and host-driven
  label refresh in DOM acceptance.
- Integrate native Venture hosts with the reusable bookmark repository and
  crash-safe versioned file adapter; direct SwiftUI acceptance exercises the
  real toolbar toggle and Cairo acceptance proves persistence across restart.
- Extract the Qt/Flutter/Compose browser controller and Cairo C ABI into the
  backend-neutral `venture-browser-cairo` package. The generated hosts retain
  their stable library and symbol names as thin compatibility surfaces.

- Add a package-owned Compose Desktop `MosaicHost` that loads the shared Rust
  browser session through JNA, mounts Cairo-rendered RGBA pixels as a native
  Compose `Image`, and forwards native wheel, hover, and pointer activation.
- Replace Compose's recording-only gate with deterministic live HTTP
  navigation, generated address and history controls, shared viewport scroll,
  link hover projection, pointer activation, and rendered-frame acceptance.
- Add a package-owned Flutter `MosaicHost` that loads the shared Rust browser
  session through Dart FFI, mounts Cairo-rendered RGBA pixels as a native
  Flutter `RawImage`, and forwards wheel, hover, and tap input without
  duplicating the Mosaic-authored chrome.
- Replace Flutter's recording-only interaction gate with deterministic live
  HTTP navigation, native address and history controls, shared viewport
  scrolling, link hover projection, pointer activation, and rendered-pixel
  acceptance. The backend matrix now builds and supplies the native bridge.
- Add the package-owned Qt `MosaicHost.cpp/.h` and Cairo-backed
  `venture-browser-qt` bridge, reusing the shared native host controller for
  live page rendering, navigation, scrolling, hover, link activation, and
  resize without duplicating Mosaic-authored chrome.
- Add a generated Qt direct-launch gate that fetches a deterministic HTTP
  page, mounts the real QML content surface, renders through Cairo, and only
  then writes its acceptance marker.
- Promote that Qt gate through live interactions: native Return in the
  Mosaic-emitted address field, Back/Forward key activation, painted-surface
  wheel scrolling, link hover projection, and pointer navigation all cross the
  package-owned C++ adapter into the shared Rust browser session.
- Provision the Linux Venture CI lane with Qt6 Quick/QML/Widgets and Quick
  Test so that gate is required rather than reported as a missing-tool skip.
- Run the primary generated SwiftUI and WinUI direct-launch interaction tests
  from the shared backend build matrix on their native hosts.
- Route the authoritative POSIX and Windows package build entry points through
  the complete generated-shell acceptance matrix after Rust contract tests.
- Add one package-owned jsdom interaction gate shared by the generated HTML
  and Web Component targets, covering native disabled controls, address edit,
  Return, Go, node-slot mounting, and host-driven prop refresh.
- Add one package-owned React/Electron DOM interaction gate for native disabled
  controls, address editing, Return and Go dispatch, and host prop refresh.
- Add direct generated Compose Desktop interaction acceptance for native
  disabled controls, address editing, Return and Go dispatch, and host-driven
  prop refresh through the package-owned Mosaic host seam.
- Add direct generated Qt Quick interaction acceptance for host hydration,
  disabled controls, address editing, Return, Go, and response refresh, using
  Mosaic part names as native QML object identities.
- Repair cross-platform acceptance discovered after native scrollbar
  projection: keep the scroll-metrics type import Apple-only, and reset the
  WinUI viewport to document start before hover/click link acceptance.
- Add direct generated Flutter interaction acceptance through an injectable
  Mosaic host, covering initial prop hydration, disabled controls, address
  editing, native Return submission, Go dispatch, and host response refresh.
- Add shared viewport-metric projection and native NSScroller/WinUI ScrollBar
  bindings inside the generated HostSurface adapters, including direct app
  interaction acceptance.
- Add shared-link hover acceptance for generated SwiftUI and WinUI surfaces:
  the Rust session resolves the URL, Mosaic's status slot displays it, and each
  native host selects its platform pointing-hand cursor.
- Extend generated SwiftUI and WinUI direct interaction acceptance through a
  failing native address commit, requiring the shared Rust transaction to
  retain the current page and history while Mosaic reprojects the failure
  status and attempted address.
- Strengthen generated SwiftUI direct interaction acceptance to require both
  cold-start history controls to expose their disabled Mosaic state and
  suppress native dispatch before the first navigation.
- Require generated SwiftUI and WinUI interaction acceptance to navigate the
  shared browser session through the Mosaic-authored address field's native
  Return/Enter `onCommit` path while retaining the existing Go-button gate.
- Require generated SwiftUI and WinUI interaction acceptance to prove native
  focus transfer from Mosaic-authored chrome into the hosted content surface.
- Strengthen generated SwiftUI and WinUI resize acceptance to require a
  successful post-reflow native frame with changed pixel dimensions.
- Extend generated SwiftUI and WinUI interaction acceptance through the native
  content surface's history shortcuts in both directions, requiring the shared
  Mosaic reducer to reproject each retained page.
- Extend generated SwiftUI and WinUI interaction acceptance through native
  wheel scrolling, requiring the production adapters to update and repaint the
  shared Rust viewport before the keyboard, link, and resize gates continue.
- Extend generated SwiftUI and WinUI interaction acceptance through a real
  native content-surface resize, requiring the production adapters to reflow
  and repaint the retained shared Rust browser session.
- Extend generated SwiftUI and WinUI acceptance through native content-surface
  link activation after the End-key scroll gate, requiring the shared Rust
  session to navigate and reproject the linked address and title.
- Extend generated SwiftUI and WinUI launch acceptance through the native
  content surface's End-key mapping and require the shared Rust viewport to
  report a real scroll-state change.
- Mosaic-authored Venture browser chrome with light and dark themes.
- Typed slots for the address, page title, status, and disabled controls.
- Typed dispatch events for Back, Forward, Home, Reload, address edits, and
  navigation.
- A compile-time ratchet tying the MIL slots and events to Venture's shared
  host-neutral chrome reducer.
- A typed `content-surface` node slot lowered through `HostSurface` for native
  viewport composition across every Mosaic package backend, including Qt,
  SwiftUI, XAML, React/Electron, Flutter, Compose, HTML, and Web Components.
- Runnable project-shell acceptance proving each backend can obtain and mount
  that content surface through its optional `MosaicHost` contract; the macOS
  SwiftUI gate builds with a real host-provided `NSView`.
- POSIX and PowerShell backend-matrix entry points that emit the same Venture
  package for all nine Mosaic targets and directly invoke each available web,
  Qt, SwiftUI, XAML, Flutter, or Compose build toolchain.
- A package-owned SwiftUI `MosaicHost` adapter that loads Venture's Rust
  dynamic bridge, hydrates generated chrome from `BrowserChromeController`,
  dispatches Mosaic events back to it, and mounts the live Metal viewport with
  native scrolling and link activation.
- A package-owned XAML `MosaicHost` adapter and `venture-browser-windows`
  Direct2D bridge that hydrate the same generated chrome contract, mount the
  live browser viewport as a WinUI `UIElement`, and keep scrolling and link
  activation in the shared Rust session.
- SwiftUI host-driven prop refresh after native Metal link activation, keeping
  the Mosaic-authored address, title, and history controls synchronized with
  the shared Rust browser session just like the generated WinUI host.
- Package-owned SwiftUI and WinUI content surfaces now accept native line,
  page, start/end, and platform history shortcuts. Both adapters translate key
  input into shared Rust scroll commands and existing Mosaic Back/Forward
  events instead of owning navigation or scrolling semantics themselves.
- Package-owned SwiftUI and WinUI content surfaces report native logical size
  changes through matching Rust resize ABIs, reflowing the retained document
  and repainting without refetching the page or duplicating chrome.
- Direct-launch acceptance for the emitted SwiftUI and WinUI applications,
  requiring each generated shell to load its package-owned Rust bridge and
  render the native content surface against a deterministic local page.
- Direct interaction acceptance for both emitted applications: the package
  hosts edit the generated native address control and activate navigation,
  then require the shared Rust session to load and title a second local page.
- Direct native history acceptance for both emitted applications: the package
  hosts activate the generated Back and Forward controls, then require the
  shared Rust session to reload and retitle both deterministic local pages.
- Direct native Reload and Home acceptance for both emitted applications: the
  generated controls must fetch a changed response at the current URL and then
  return to the shared session's home URL before the gate succeeds.
- The XAML host writes rendered BGRA pixels through WinRT's supported
  `IBuffer.AsStream()` projection, avoiding a native COM projection crash in
  the emitted WinUI application.
- The Mosaic-authored address field and toolbar buttons retain their MLL part
  names as native SwiftUI and WinUI automation identifiers, establishing one
  cross-platform identity contract for direct interaction gates.
