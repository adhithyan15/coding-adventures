# Venture browser chrome

This package is the shared Mosaic source of truth for Venture's native browser
chrome. It authors the title, Back, Forward, Home, Reload, Stop, address input, Go
action, bookmark toggle and catalog, session-history catalog, Copy Address, Open in New Window, Save Page, Print Page,
Share Page, Page Information, bounded page zoom, View Source, and find-in-page controls, status
line, disabled states, and dispatch contract once
in MIL, MLL, and MSL.

Navigation, library, and page utility controls occupy separate shared rows so
native hosts do not clip the address field or controls at ordinary window
widths, and no toolkit owns a divergent wrapping policy.

The retained View Source snapshot is presented in a bounded shared scroll
viewport, keeping long documents inspectable without displacing the native
page surface.

The package intentionally does not draw a web page. `venture-browser-core`
owns navigation and the URL-to-paint pipeline. The `content-surface` node slot
now lowers through Mosaic's `HostSurface` primitive on every package backend:
React/Electron, SwiftUI, Qt Quick, Web Components, HTML, XAML, Flutter, and
Compose. Each host supplies its native node/component/widget (for example a
Metal `AnyView`, Qt `Component`, or Direct2D-backed `UIElement`) without
recreating the surrounding chrome in backend-specific UI code.

## Contract

- Slots carry the current address, page title, status text, bookmark label,
  bookmark/history catalog selection, retained history-entry title, and host-derived disabled flags; the host supplies
  the native page renderer as a node slot.
- Emits carry Back, Forward, Home, Reload, Stop, address edits, Navigate, the
  storage-neutral bookmark and identity-preserving history catalog commands, host-neutral Copy Address and Open
  in New Window transactions, a host-neutral Save Page download, and a
  host-neutral Print Page, Share Page, Page Information, View Source, and Copy
  Source requests.
- `venture-browser-core::BrowserChromeController` is the shared reducer and
  slot projection for that exact contract.
- `venture-browser-core` also owns the generated Mosaic event decoder and the
  complete native bridge response codec. macOS, Windows, and Cairo only
  translate C strings and return the shared JSON envelope, so slot names,
  value requirements, effects, and disabled-state projection cannot drift by
  toolkit.
- `venture-browser-core::BrowserHostController` owns the native-host state
  machine around that reducer: load status, transactional synchronization,
  scrolling, native scrollbar offsets, link activation, and hover projection
  are shared by the macOS and Windows bridges. Platform crates supply only
  their text/page composition and final paint backends.
- `BrowserSession` owns the 50%-200% page scale and maps physical host surfaces
  to logical layout width, height, and paint scale. Zoom reflows the retained
  page without refetching or changing history; native bridges only repaint.
- Stop remains disabled until the committed page has outstanding stylesheet or
  image work. Core advances the navigation generation, settles every retained
  pending resource for fallback reflow, and emits the exact ordered
  cancellation requests through one typed host effect. Late completions,
  history, the address draft, and the committed document follow the same
  policy on every backend.
- Access keys retain an independent document order through layout and paint so
  targets with negative `tabindex` remain available without entering Tab
  traversal. Core resolves normalized duplicates, disabledness, modal scope,
  focus, and activation; native adapters only translate the platform modifier
  chord and forward one character through their matching `access_key` ABI.
- Find-in-page retains one bounded query and result sequence in core. Visible
  text matching spans inline formatting descendants without crossing block or
  fixed-position boundaries; every contributing paint fragment remains one
  logical result. Wrap state, automatic reveal, result labels, diagnostics, and
  backend-neutral paint highlights are shared. The same retained state owns
  whether the conditionally rendered Mosaic bar is open; generated hosts only
  forward open, query, next, previous, and close events.
- Session History projects the complete ordered navigation stack from stable
  entry identifiers rather than URLs. The shared panel owns wraparound
  selection and direct traversal, so repeated URLs retain independent form,
  editing, and scroll snapshots while generated hosts only forward semantic
  open, previous, next, navigate, and close events.
- View Source never refetches the page. Core retains the exact response text,
  projects it into one closable Mosaic source panel for every generated shell,
  and also escapes it into a synthetic `<pre>` HTML document carried by the
  typed `open-auxiliary-document` effect for richer platform presenters.
  Copy Source sends those same retained bytes through the existing typed
  clipboard effect, leaves the panel open, and projects the shared `Page source
  copied` status. Toolkit code does not parse, select, escape, or reconstruct
  source.
- Copy Address resolves the committed history URL rather than the editable
  address draft and emits one typed clipboard-write effect. Generated hosts
  only present that text through their native clipboard API; URL selection,
  disabledness, status projection, and effect encoding stay shared.
- Open in New Window resolves that same committed URL and emits the existing
  typed browsing-context effect as a `_blank` GET request with `noopener`.
  Generated hosts only invoke their presenter seam; target, request, security,
  disabledness, and status policy remain shared.
- Save Page resolves the committed loaded page rather than the editable address
  draft and emits the existing typed download effect as a GET request. Generated
  hosts only invoke their download presenter seam; request selection,
  disabledness, status projection, and effect encoding stay shared.
- Print Page resolves the retained page's final address and normalized title,
  then emits one typed print effect without navigating, refetching, or reading
  the address draft. Generated hosts only invoke their platform print presenter;
  page identity, disabledness, status projection, and encoding remain shared.
- Share Page resolves the same retained final address and normalized title,
  then emits one typed share effect without navigating, refetching, or reading
  the address draft. Generated hosts only invoke their platform share presenter;
  page identity, disabledness, status projection, and encoding remain shared.
- Page Information snapshots the retained request URL, final response URL,
  normalized title, response status, and image/stylesheet resource and failure
  counts without navigating or refetching. Mosaic renders the same retained
  snapshot in a shared closable panel on every generated host, while richer
  platform presenters can still consume the typed effect; response identity,
  diagnostics, lifecycle, disabledness, and encoding remain shared.
- Both themes expose the same parts and interaction states.
- `tests/package_compiles.rs` guards the package contract; the package artifact
  builder compiles these exact sources, emits project shells, and verifies a
  real host-surface mount for every backend in its exhaustive `Backend::ALL`
  list.
- The project-shell gate also verifies that every backend obtains the native
  node through its optional `MosaicHost` seam rather than substituting its
  sample placeholder. On macOS, the generated SwiftPM app is compiled with a
  real host-provided `NSView`.
- The SwiftUI project receives a package-owned `MosaicHost.swift` adapter. It
  dynamically loads `libventure_browser_macos.dylib`, projects the shared
  `BrowserChromeController` props, sends generated Mosaic events back through
  the shared reducer, and mounts the live Metal page renderer as the
  `content-surface` `NSView`. Native link activation asks the generated Mosaic
  host state to reproject address, title, and history slots from that same Rust
  browser session rather than reimplementing them in Swift.
- The XAML project receives the matching package-owned `MosaicHost.cs`
  adapter. It loads `venture_browser_windows.dll`, projects that same shared
  reducer into generated WinUI controls, and mounts Direct2D-rendered pixels
  in the generated `content-surface` `UIElement`. Pointer-wheel scrolling and
  link activation call back into the same Rust browser session. The direct
  generated-app gates inject native wheel deltas and require those production
  paths to scroll and repaint the shared viewport.
- The Qt project receives a package-owned `MosaicHost.cpp/.h` adapter and the
  Qt-named copy of the backend-neutral `venture-browser-cairo` dynamic
  library. The adapter hydrates the same generated chrome contract and mounts
  a Cairo-rendered `QQuickPaintedItem`; resize,
  wheel, keyboard scroll, hover, and link activation all delegate to the
  shared `BrowserHostController` instead of owning Qt-specific browser state.
  Its direct generated-app gate edits the Mosaic-emitted address field, drives
  Back and Forward with native key input, scrolls the real painted item, and
  activates a live HTML link through Qt hover and pointer events.
- The Flutter project receives a package-owned `MosaicHost` adapter that loads
  the shared Rust/Cairo bridge through Dart FFI, hydrates the generated native
  controls from `BrowserHostController`, and mounts live RGBA page pixels as a
  `RawImage`. Pointer wheel, hover, and tap input stay in Flutter's native
  element tree while navigation and browser state remain in the shared Rust
  session.
- The Compose Desktop project receives a package-owned `MosaicHost` adapter
  that loads the same Rust/Cairo session through JNA and mounts its RGBA frame
  as a native Compose `Image`. Generated address/history controls and native
  scroll, hover, and pointer input all update that one shared session.
- Client-side image maps are resolved and scaled in shared Rust layout/paint.
  Rectangle, circle, polygon, and default areas reuse each host's existing
  pointer surface, while stable area accessibility keys enter the same shared
  browsing-context and download transaction as ordinary links.
- The native content surfaces are keyboard focus targets. Arrow, Page,
  Space/Shift-Space, Home, and End keys use the exact semantic scroll-command
  contract owned by `venture-browser-core`; Command-Left/Right on macOS and
  Alt-Left/Right on Windows reuse the Mosaic `onBack`/`onForward` reducer
  events and reproject chrome props after navigation. The direct generated-app
  gates require both native history shortcuts to traverse a real linked page.
- Tab and Shift+Tab enter one shared page-focus reducer spanning links, form
  controls, details summaries, image-map areas, generic authored `tabindex`,
  and contenteditable surfaces. Positive ordering, exclusions, modal
  containment, visibility scrolling, activation, accessibility geometry, and
  focus rings remain identical across SwiftUI, WinUI, Qt, Flutter, and Compose.
- Editable page controls keep Unicode grapheme/word movement, selection,
  click-count policy, bounded undo/redo, drag autoscroll, clipboard flavor
  negotiation, and accessibility actions in `browser-form-controls`.
  SwiftUI, WinUI, Qt, Flutter, and Compose translate native editing shortcuts
  to shared semantic names rather than maintaining toolkit-specific edit
  histories.
- Typed page inputs enforce Unicode-scalar `maxlength`, validate email and URL
  syntax, and parse and step finite number values through the same retained
  reducer. Hosts consume reusable current/min/max/step, `inputmode`, validity,
  and selection-capability state; Arrow Up/Down and accessibility value actions
  never move numeric policy into generated toolkit adapters.
- Choice and range controls retain ordered multi-selection, disabled-option
  filtering, checkbox mixed state, form-scoped radio navigation, and normalized
  slider values in the same reducer. Every host already forwards the semantic
  arrows, Home/End, activation, and accessibility actions consumed by this
  shared state; submission emits only live enabled selections.
- Date, month, ISO week, time, datetime-local, and simple color inputs use
  shared canonical parsers, bounds, step alignment, normalized accessibility
  value text, and successful serialization. Existing host semantic arrows,
  Home/End, and accessibility SetValue/Increment/Decrement enter that reducer;
  no generated host owns locale parsing or picker state.
- File inputs emit a path-free picker request containing normalized
  accept/multiple policy. Hosts return opaque IDs, display names, media types,
  and bounded bytes to the shared reducer; layout and paint receive only
  sanitized display names, while submission builds deterministic bounded
  multipart/form-data bodies and reset clears the retained file list.
- Image submit buttons serialize bounded control-local pointer coordinates;
  keyboard and accessibility activation serialize `(0, 0)`. Live
  text/search/textarea `dirname` fields use shared inherited or Unicode
  `dir=auto` directionality and remain adjacent in document order.
- Native activation and scripted form calls share cancelable invalid,
  submit, and reset dispatch plus mutable `formdata` entries. Navigation waits
  for synchronous handlers and bounded reserialization, so every generated
  host observes the same lifecycle order and cancellation policy.
- Form controls expose shared dirty/default state and autocomplete group
  descriptors. Bounded autofill blocks credentials unless explicitly allowed,
  emits `input` before `change`, and Back/Forward restores public values plus
  custom-element state without placing file payloads in session history.
  Stable entry identifiers keep repeated URLs independent and restore each
  entry's clamped logical scroll offset through the same shared session.
- Disabled fieldsets, including the first-legend exception, are resolved in
  shared render/control state. Explicit and implicit labels use shared hit
  regions and semantic activation, so generated hosts only forward pointers.
- Native SwiftUI and WinUI surface-size changes use matching Rust resize ABIs.
  The shared session recomposes its retained render tree for the new logical
  viewport, preserves and clamps scroll state, updates hit regions, and
  repaints without refetching the HTML document.
- Platform-native integration gates build and directly launch the emitted
  SwiftUI and WinUI applications against a local deterministic page. Each app
  must load its package-owned bridge and render the native `content-surface`
  before writing its acceptance marker.

## Build every backend

Venture owns a cross-platform acceptance entry point for the complete Mosaic
backend matrix. Both scripts compile this exact MIL/MLL/MSL package, emit all
nine project shells, and then invoke the native build available for each
backend on the current machine:

```sh
./scripts/build-all.sh
```

```powershell
.\scripts\build-all.ps1
```

Repository package CI reaches those same scripts through `BUILD` on POSIX and
`BUILD_windows` on Windows, after the Rust package-contract tests pass.
Generated web acceptance projects pin their audit command to npm 11.19.1,
preserving the high-severity gate through npm's supported bulk advisory API;
bounded retries absorb maintenance windows without suppressing persistent errors.
The POSIX wrapper stays `/bin/sh` compatible because the repository build tool
interprets `BUILD` contents itself; Bash-specific logic remains in
`scripts/build-all.sh`.

The package contract also runs `venture-browser-visual-fixtures`, a reusable
Mosaic-era page and resource corpus that fixes deterministic geometry and
structural RGBA screenshots for mixed inline text, preformatted blocks,
external and imported author CSS, element style attributes, custom properties,
viewport media, attribute/structural selectors, shorthand box geometry,
percentage and font-relative lengths, min/max and auto sizing, border-box and
per-side border paint, text alignment, and white-space flow,
decoded and failed images, scoped counters, generated pseudo-content,
inside/outside list markers, wrapped links, and multiple scroll states. Full
font-raster screenshots are retained as diagnostics while exact structural
screenshots mask platform glyph pixels. Production adapter tests sweep the
same fixture through Cairo (shared by Qt, Flutter, and Compose), Metal, and
Direct2D, using portable frame probes instead of toolkit-owned HTML or golden
files. The same fixture also drives document-first subresource acceptance. It
records the pending placeholder frame, dispatches typed stylesheet/image
requests through the host-neutral scheduler contract, enqueues imports exposed
by completion effects, applies results out of order, and requires deterministic
convergence without refetching retained page state. CSS syntax, import/cycle
policy, cascade order, media filtering, and computed values
remain in shared Rust packages; native and web toolkits only schedule bytes and
present the resulting scene.
Generate the six inspectable PNGs with:

```sh
cargo run -p venture-browser-visual-fixtures --example capture -- target/venture-visuals
```

React and Electron run their production builds; HTML and Web Components run
JavaScript syntax checks plus one shared package-owned jsdom interaction gate;
SwiftUI, Qt, XAML, Flutter, and Compose invoke their native toolchains. React
and Electron also run the same package-owned DOM
interaction gate against their shared generated renderer, covering disabled
controls, address editing, Return, Go, bookmark and View Source dispatch, and host-driven prop
refresh. The
HTML/Web Component gate drives each target's real host runtime, including
disabled dispatch suppression, node-slot mounting, Return, Go, bookmarks, View Source, and
`mosaic-host-ready` refresh. The Flutter gate builds the shared Rust/Cairo
bridge and pumps the emitted `MosaicApp` against deterministic HTTP pages. It
requires live page pixels and drives the generated address field, Back/Forward
controls, pointer scrolling, link hover projection, and link activation
through the package-owned FFI host.
The Qt gate runs the same chrome contract through Qt Quick Test against the
emitted part-backed native controls and a recording `mosaicHost` seam as a
fast emitter-contract test. On Linux and macOS with Qt and CMake available,
the authoritative interaction gate directly launches the generated
application against deterministic HTTP pages. It requires the real Rust/Cairo
bridge, native address and history control input, shared viewport scrolling,
live-link hover projection, pointer activation, and a final rendered frame
before success.
The Compose gate uses emitted Mosaic-part test tags and the package-owned live
host to drive native controls against deterministic HTTP pages. It requires a
real Cairo frame, address and Back/Forward navigation, viewport scrolling,
live-link hover projection, pointer activation, and host prop refresh.
On macOS and Windows, the matrix also runs the generated SwiftUI or WinUI
application's direct launch-and-interaction test after compiling its emitted
project, so package-level CI cannot stop at a shell-only build.
Platform-exclusive builds are explicitly deferred to their
native host; missing host-applicable toolchains are reported as skips. Pass
`--strict` on POSIX or `-Strict` on PowerShell to reject those missing
toolchains in a provisioned macOS, Windows, or Linux build job. `--emit-only` /
`-EmitOnly` remains useful for inspecting all generated projects without
claiming that their native builds passed.

On macOS the matrix also builds the Venture Rust dynamic library and places it
next to the generated SwiftUI project. Run the native shell from that directory
with `swift run`; set `VENTURE_START_URL` to override the initial page or
`VENTURE_BROWSER_LIBRARY` to load a bridge from another absolute path.

On Windows the PowerShell matrix builds `venture-browser-windows`, copies its
DLL beside the generated WinUI project, and runs the x64 `dotnet build`. The
generated project copies that native bridge next to the executable so its
package-owned `MosaicHost.cs` can load it without a handwritten Win32 chrome
layer.

On Qt-capable Linux and macOS hosts, both matrix scripts build the shared
`venture-browser-cairo` library, copy it into the generated Qt project under
the stable Qt library name, compile the C++/QML shell, and run
`qt_project_launch` with the direct-launch interaction gate required. Other
workspace test environments may skip that one native launch test when CMake
or Qt6 is unavailable; the package matrix does not.
Repository CI provisions those Qt6 dependencies on its Linux Venture lane so
the generated project build and direct launch are mandatory there.

On Flutter-capable macOS and Linux hosts, the matrix copies that same neutral
Cairo library under the stable Flutter name, runs the live widget interaction
gate, and then builds the native Flutter runner for that host.

On JDK 21 and Gradle-capable desktop hosts, the matrix copies that same neutral
Cairo library under the stable Compose name, supplies its absolute path to the
JNA host, and runs the live native interaction gate before the Compose build.

The macOS and Windows Rust package tests are the authoritative direct-launch
gates. Each test builds its platform bridge in an isolated temporary target
before emitting and launching the generated project:

```sh
cargo test -p venture-browser-macos
```

```powershell
cargo test -p venture-browser-windows
```

These gates launch the generated window, render the host surface, edit and
navigate the native address control, and invoke the Mosaic-authored Back,
Forward, Reload, Home, and bookmark controls. Bookmark acceptance requires the
native control to persist an add, reproject "Remove Bookmark", persist the
removal, and reproject "Bookmark" before navigation continues. They then focus
the emitted native content
surface. After the Go-button path returns Home, the gates edit the address
again and send native Return/Enter input, requiring Mosaic's shared
`HostInput onCommit` lowering to dispatch `onNavigate` before they return Home
again. They then require a wheel delta, project the shared viewport metrics
into an NSScroller or WinUI ScrollBar, drive an absolute Rust scroll offset
through that native control, and finally send an End-key command. Before
surface input begins, each host must prove that focus moved from generated
chrome into the real native content surface. From that scrolled state, each
host must return to
document start, activate a real HTML link through the native surface pointer
path, first requiring shared link hit-testing to project its URL into Mosaic's
status slot and select the native pointing-hand cursor, and then observe the
shared Rust session reproject the linked address and title into the generated
chrome. The gates then use Command-Left/Right or
Alt-Left/Right to traverse that shared history in both directions before they
resize the real native content surface and require the production
adapter to reflow that retained shared session and produce a successful native
frame whose pixel dimensions match the resized surface before reporting
success. Every transition must update the shared browser session before the
shell reports success.

This package is a browser-wiring milestone, not a claim of complete Venture or
HTML conformance.

Form-associated custom elements are also host-neutral. The shared session owns
attachment, reassociation, value/restoration state, validity, lifecycle
callbacks, accessibility projection, and document-ordered submission. The
generated SwiftUI, WinUI, Qt, Flutter, Compose, React, Electron, HTML, and Web
Component hosts all consume that contract rather than introducing a toolkit
specific ElementInternals model.

The same host-neutral boundary now covers script-style form lifecycle calls.
`requestSubmit` verifies form ownership and submitter eligibility,
`checkValidity` and `reportValidity` share cancelable invalid events, and
mutable `formdata` handlers complete before a transactional navigation commit.

Form restoration and autofill use the same boundary. Generated hosts submit
only bounded purpose/value transactions and translate ordered mutation events;
the shared session owns credential gating, typed normalization, history
snapshots, dirty flags, and deferred custom-element restore callbacks.

Datalist pickers use that boundary as well. HTML parsing resolves option
metadata onto referencing controls, the shared reducer performs bounded
filtering and typed normalization, and host adapters receive a compact JSON
projection plus semantic move/commit/cancel actions. Toolkits never decide
which suggestions are valid or whether Enter commits versus submits a form.

## Releases

Venture follows Semantic Versioning on a coordinated pre-1.0 product line.
The canonical version is stored in `VERSION` and must match the browser core,
native bridges, smoke harness, and Mosaic package manifests. Release tags use
`venture-vMAJOR.MINOR.PATCH`; pushing a matching tag builds generated backend
projects plus Linux, macOS, and Windows native bridges, then publishes them as
a GitHub prerelease with SHA-256 checksums.

The release validator rejects `1.0.0` and later versions until Venture's
readiness criteria are explicitly declared complete.

The private HTML/Web Component acceptance package retains jsdom 25.0.1 and
overrides its parse5 edge to patched 8.1.1 (entities 9). It requires Node
`^20.19.0 || >=22.12.0` for CommonJS loading of these ESM dependencies. This is
a build/test dependency; `npm audit` remains enforced without advisory exceptions.
