# BR01 — Venture: A Cross-Platform Native Web Browser

## Overview

Venture is a cross-platform native web browser built entirely from educational
packages in the coding-adventures monorepo. Rather than embedding a massive
rendering engine like Chromium or Gecko, Venture is a **thin orchestrator** — a
shell that wires together a pipeline of small, focused crates that each handle
one step of turning a URL into pixels on screen.

**Venture v0.1** targets feature parity with **NCSA Mosaic 1.0** (1993), the
browser that made the World Wide Web accessible to ordinary people.

### Why Mosaic?

NCSA Mosaic was released on **April 22, 1993** by Marc Andreessen and Eric Bina
at the University of Illinois at Urbana-Champaign. Before Mosaic, web browsers
existed — Tim Berners-Lee's WorldWideWeb (1990), ViolaWWW (1992), Erwise
(1992) — but they were academic tools used almost exclusively by researchers.

Mosaic changed everything:

- **Inline images** — previous browsers opened images in separate windows.
  Mosaic rendered `<img>` tags directly in the document flow, making pages
  visually rich for the first time.
- **Proportional fonts** — earlier browsers used monospace text exclusively.
  Mosaic used Times New Roman and other proportional typefaces, making pages
  feel like printed documents.
- **Friendly GUI** — toolbar buttons for Back, Forward, Home, and Reload. A
  URL bar you could type into. A status bar showing loading progress. These
  conventions survive unchanged in every browser today.
- **Cross-platform** — versions shipped for X Window System (Unix), Macintosh,
  and Windows, bringing the web to every desktop.

Mosaic was the **Macintosh moment** for the web. Within 18 months of its
release, web traffic went from 0.1% of internet backbone traffic to 97%.
Andreessen left UIUC to co-found Netscape, and the browser wars began.

Venture v0.1 recreates this experience using the coding-adventures package
ecosystem. The web in 1993 was simple enough that a single developer can
understand the entire stack — from TCP socket to rendered pixel — and that is
exactly the educational goal.

## Implementation Status

The current `html-parser` corpus gates are complete: the checked WPT
tree-construction audit and html5lib tokenizer audit both ratchet missing
upstream cases at zero. The `html-to-layout` package now provides the first
executable browser seam from `BrowserRenderTree` to the shared Layout IR and
`layout-block`.

That does not make Venture complete. The shared layout path now uses the
producer-neutral `layout-inline` component for word fragmentation, measured
baseline alignment, explicit/preformatted line handling, and per-line semantic
wrapper geometry. Wrapped links therefore expose tight hit regions instead of
one oversized atomic box. The `html-to-paint` composition package carries
canned HTML through shared layout into a backend-neutral `PaintScene`, extracts clickable
link regions, resolves host-fetched GIF/JPEG image bytes into shared pixels,
and proves text and inline-image scenes rasterize to RGBA pixels with Cairo.
Fetch/decode failures now render clipped bordered HTML `alt` text. The concrete
`http1-client` now composes URL parsing, bounded TCP I/O, HTTP response framing,
and relative redirects into a synchronous HTTP/1.0 GET transport. Browser
render-tree extraction can now use the final fetched document URL as its
fallback base, so relative links and inline images remain fetchable even when
the page omits `<base>`. `venture-browser-core` now owns the in-memory
Back/Forward/Home/Reload model and composes an injectable page fetch through
document-URL-aware parsing, layout, paint, and synchronous image resolution.
Its acceptance path carries a redirected canned page and GIF resource through
Cairo to RGBA pixels. The core also owns clamped vertical scroll geometry,
scroll-aware link hit-testing, and viewport scene translation.
`BrowserViewport` binds those policies to the current loaded page and resets
scroll coherently when the page changes. `BrowserSession` now dispatches native
navigation commands and content-link activation through transactional page
loads, preserving the prior history and viewport on failure. The remaining
browser gate is now being closed on macOS first. The shared
`programs/mosaic/venture-browser` package authors Venture's title bar,
navigation controls, address input, status line, and interaction states once
in MIL, MLL, and MSL, with acceptance coverage for native SwiftUI and WinUI
lowering. `BrowserChromeController` maps that exact slot/event contract onto
`BrowserSession`, including transactional address drafts, redirect
synchronization, and history-derived disabled states.
The Mosaic kernel now exposes a typed `HostSurface` composition primitive;
Venture's MIL declares the native page renderer as a node slot that lowers to
SwiftUI `AnyView` and WinUI `ContentPresenter` rather than an empty placeholder.
The package builder now carries that same slot through runnable project shells
for every registered backend (React, Electron, SwiftUI, Qt, WebComponent, HTML,
XAML, Flutter, and Compose). Its macOS acceptance gate compiles the generated
SwiftPM shell with a real host-provided `NSView`, while the other shell gates
verify their backend-native host-object seams.
`venture-browser-macos` loads an HTTP page with native CoreText services,
creates an AppKit `CAMetalLayer`, and presents the viewport through
`paint-metal`. Native AppKit wheel events
drive the shared clamped viewport and Metal repaint path. Primary-button events
now use top-left viewport coordinates to activate links through transactional
page loads, update the title, and repaint across repeated navigation. Named
AppKit navigation keys now drive clamped viewport scrolling and Metal repaint.
Command-Left/Right now reload Back/Forward history entries through the shared
transactional session, update the native title, and repaint. The package-owned
SwiftUI and WinUI `MosaicHost` adapters join generated chrome,
`BrowserChromeController`, and the live Metal or Direct2D Venture page renderer
through thin dynamic Rust bridges. They carry address and navigation events,
native scrolling, link activation, keyboard navigation, and logical surface
resize through one browser session without handwritten platform chrome. Resize
reflows the retained render tree, image placement, link regions, and scroll
bounds without refetching the HTML document. Direct launch acceptance now
builds and starts the emitted SwiftUI and WinUI applications, loads each
package-owned native bridge, and requires a rendered host-surface readiness
signal. Direct UI interaction acceptance covers navigation, history, failure
retention, focus, pointer activation, wheel and keyboard scrolling, resize,
repaint, and bookmark toggling on the primary native path. The Qt, Flutter,
and Compose shells reuse one Cairo bridge and browser session rather than
forking browser behavior into toolkit code. The prioritized gaps below still
keep the browser shell from being complete.

### Prioritized Browser Completion Backlog

Completed convergence foundations: exact zero-missing HTML tokenizer/tree
construction ratchets; native generated-host interaction gates; shared
scrollbars, hover status, and cursors; reusable fragmented/international inline
layout; deterministic real-page visual acceptance; and host-neutral flex,
grid, positioned/clipped, table, float, fragmented inline-box, and intrinsic
replaced formatting contexts; scoped generated content and marker boxes; and
backend-neutral visual effects with transformed hit regions.
The shared browser path also carries layered gradients/images, painting boxes,
repeat geometry, and elliptical corner paths through `layout-backgrounds`.

Generated/marker convergence is complete: `layout-generated` owns CSS counter
scopes and formatting, content evaluation, typed extension metadata, and
diagnostics; `html-to-layout` maps pseudo-element cascade plus HTML list
ordinals into ordinary text boxes; and shared block layout supplies outside
marker gutters while inside markers remain in normal inline flow. The browser
fixture ratchets layout and paint through the same host-neutral pipeline.

Visual-effect convergence is complete for the bounded profile:
`layout-effects` owns typed transforms, origins, opacity, filters, blend modes,
isolation, diagnostics, and device-pixel resolution; `html-to-layout` maps CSS
effects, one box/text shadow, and uniform border radii into shared metadata;
`layout-to-paint` isolates each affected subtree in one group or layer; and
`html-to-paint` composes identical transforms into conservative link bounds.
The shared effects fixture ratchets geometry and scene semantics while backend
capability profiles remain responsible for exact filter fidelity.

Completed in the visited-link convergence phase: `browser-navigation` owns
canonical, fragment-insensitive URL membership and reusable history;
`BrowserSession` commits only successful final response URLs transactionally;
HTML styling consumes a narrow visited callback; and Layout IR carries inherited
text decoration into shaped-width underline paint using CoreText/DirectWrite
metrics or a device-pixel-safe fallback. Redirect, failure, reload, history,
reflow, layout, and paint tests cover the complete seam.

Completed in the bookmark convergence phase: `browser-bookmarks` owns the
storage-neutral canonical model, ordered catalog, repository boundary, and
save-before-commit transaction; `browser-bookmarks-file` supplies bounded,
versioned JSON with native profile paths and crash-safe atomic replacement;
`BrowserSession` owns bookmark commands; and all generated Mosaic hosts share
one toggle and catalog contract. The shared controller projects count, title,
canonical address, and selection position, owns wraparound traversal, and
opens the selected entry through ordinary navigation. Adapter, restart,
rollback, generated-host, and direct native tests cover the complete seam.

Completed through the typed input value phase: `browser-form-controls` owns
selection, composition, editor presentation, generated-Unicode grapheme and
shared word movement, click-count selection, bounded drag autoscroll, and
per-control undo/redo. Typed plain/HTML clipboard and accessibility actions
flow through `BrowserSession`; native adapters translate shortcuts and host
events without taking ownership of value, selection, or history policy. The
same reducer now enforces live Unicode-scalar `maxlength`, validates email and
absolute URL syntax, parses and steps bounded numbers, restricts numeric public
selection, and publishes reusable value diagnostics and accessibility range
metadata. Advanced choice/range convergence adds ordered multi-selection,
disabled-option filtering, checkbox mixed state, scoped radio arrow movement,
normalized sliders, reusable accessibility actions, and live successful-control
serialization. Temporal/color values, path-free files and multipart bodies,
image coordinates, and Unicode `dirname` fields now converge through the same
planner. Form-associated custom elements add attachable internals with bounded
values/restoration state, ownership reassociation, validity anchors/messages,
typed disabled/reset/restore callbacks, label/accessibility projection, and
document-ordered serialization. Scripted form lifecycle dispatch now adds
validated `requestSubmit`, shared check/report/submit validation modes,
cancelable invalid/submit/reset events, bounded mutable form-data entries, and
navigation only after synchronous handlers finish. Form state restoration and
autofill now add shared dirty/default projection, bounded privacy modes,
autocomplete grouping, ordered mutation effects, Back/Forward snapshots, and
deferred custom-element callbacks. Datalist convergence now resolves authored
option metadata into the retained tree, bounds and normalizes shared queries,
tracks one keyboard/accessibility active option, and emits ordered mutation
events when semantic native picker actions commit. Shared live output,
meter, and progress semantics now recalculate and reset through one retained
model. Dialog and popover convergence promotes open surfaces into a shared top
layer, routes invoker/accessibility commands, owns modal focus, light-dismiss,
and Escape policy, and publishes transformed hit regions without toolkit-owned
visibility state. Same-document fragment convergence now strips anchors before
transport, resolves decoded `id` and legacy named targets from shared layout,
and performs history scrolling without replacing retained page state. Stable
navigation-entry identities now key bounded public form/custom-element state
and logical scroll offsets, preserving independent repeated URLs and fragment
traversals without host-owned restoration policy. Shared sequential focus now
also includes shape-aware image-map areas, authored generic `tabindex` targets,
and contenteditable surfaces. Layout and paint retain names, roles, transformed
geometry, and top-layer ancestry while the session owns ordering, modal
containment, scrolling, accessibility state, and focus rings without a new
host ABI. The
tracked acceptance backlog is complete; each next phase starts from a fresh
cross-host audit, and the work it finds is filed as issues labelled
[`venture`](https://github.com/adhithyan15/coding-adventures/issues?q=is%3Aopen+label%3Aventure).

The latest audit closes the remaining source-copy gap. Browser core retains the
exact response text while Mosaic renders its title, committed address, raw
source, and Copy Source control in a shared closable panel. Copying reuses the
typed clipboard effect, keeps the panel open, and reports `Page source copied`;
the existing typed auxiliary-document effect remains available for richer
platform presentation. A generated shell therefore cannot silently discard,
refetch, or reconstruct source in toolkit code.

These are browser-wiring and acceptance items. They do not relax the exact
zero-missing WPT tree-construction or tokenizer coverage ratchets, and they do
not imply complete browser conformance.

## Where It Fits

Venture sits at the top of the stack. It is a **program** (not a library) that
consumes nearly every layer of the coding-adventures package ecosystem:

```
Layer 7 — Programs
  └── BR01 Venture Browser  ← you are here

Layer 6 — Platform Paint VMs
  ├── P2D06 paint-vm-direct2d (Windows)
  ├── P2D07 paint-vm-gdi (Windows fallback)
  └── P2D08 paint-vm-cairo (Linux, future)

Layer 5 — Layout & Paint Translation
  ├── html-to-layout
  ├── layout-effects
  ├── layout-backgrounds
  ├── layout-block
  └── layout-to-paint

Layer 4 — Document Model
  ├── html-parser / dom-core
  ├── layout-ir
  └── paint-instructions

Layer 3 — Protocol Parsers
  ├── http1.0-lexer / http1.0-parser / http1.0-client
  └── html-lexer / html-parser

Layer 2 — Network Primitives
  ├── tcp-client
  └── frame-extractor

Layer 1 — Data Formats
  ├── url-parser
  └── text-measure-directwrite
```

Every box is a separate crate. Improving any crate automatically improves the
browser. Adding CSS support in the future means adding a `css-lexer`,
`css-parser`, and updating `html-to-layout` — Venture itself barely
changes.

## Concepts

### The Browser as a Pipeline

A web browser is fundamentally a **data transformation pipeline**. A URL goes
in, pixels come out. Each stage transforms one representation into the next:

```
URL (string)
  │
  ▼
url-parser ──────────────────► ParsedUrl { scheme, host, port, path }
  │
  ▼
tcp-client ──────────────────► TcpStream (raw bytes)
  │
  ▼
http1.0-client ──────────────► HttpResponse { status, headers, body }
  │
  ▼
html-parser ─────────────────► BrowserRenderTree (display-ready HTML tree)
  │
  ▼
html-to-layout ───────────────► LayoutNode (styled tree with fonts/colors)
  │
  ▼
layout-block ────────────────► PositionedNode (x, y, width, height for each node)
  │
  ▼
layout-to-paint ─────────────► PaintScene (list of draw commands)
  │
  ▼
paint-vm-direct2d ───────────► Pixels on screen
```

This pipeline architecture means:

1. **Each stage is independently testable.** You can unit-test the HTML parser
   without a network connection. You can test layout without a window.
2. **Each stage is independently replaceable.** Swap `paint-vm-direct2d` for
   `paint-vm-metal` and you have macOS support — no other code changes.
3. **The browser shell is trivial.** It just calls each stage in sequence and
   manages user interaction (clicks, scrolling, navigation).

### Navigation Model

A browser's navigation state is two stacks and a pointer:

```
     back_stack          current_url         forward_stack
    ┌──────────┐                             ┌──────────┐
    │ page_1   │        page_3               │ page_4   │
    │ page_2   │                             │ page_5   │
    └──────────┘                             └──────────┘

    Navigate to X:  push current → back_stack, clear forward_stack, current = X
    Back:           push current → forward_stack, current = back_stack.pop()
    Forward:        push current → back_stack, current = forward_stack.pop()
    Home:           navigate to home_url (same as Navigate)
    Reload:         re-fetch current_url, re-run pipeline
```

This is the same model every browser uses today. The back and forward stacks
are `Vec<String>` — just lists of URLs.

### Hit-Testing

When the user clicks somewhere in the content area, the browser needs to
determine what they clicked on. This is **hit-testing**: given an (x, y) screen
coordinate, find the element at that position.

The `html-to-paint` stage records each positioned link as a `LinkRegion` in
logical document-content coordinates:

```rust
struct LinkRegion {
    rect: Rect,         // bounding box in content coordinates
    url: String,        // destination URL
}
```

On mouse click:
1. Adjust click position by scroll offset: `content_y = click_y + scroll_y`
2. Linear scan through link regions (fine for Mosaic-era page complexity)
3. If a region contains the point → navigate to that URL
4. If no region matches → do nothing

`extract_link_regions` and `hit_test_link` implement these geometry steps.
The reusable `browser-navigation` package owns history and canonical visited
identity; host event dispatch and persistence policy remain browser-shell
responsibilities.

### Scrolling

The content of a web page is typically taller than the window. Scrolling shifts
which portion of the content is visible:

```
                    ┌─────────────────┐
                    │  viewport_height │
    scroll_y = 0 → │  ╔═══════════╗  │ ← visible region
                    │  ║           ║  │
                    │  ║  content  ║  │
                    │  ║           ║  │
                    │  ╚═══════════╝  │
                    │                 │
                    │  (more content  │
                    │   below...)     │
                    │                 │
                    │content_height   │
                    └─────────────────┘

Scroll down → scroll_y increases → viewport slides down the content
Clamped to: 0 <= scroll_y <= max(0, content_height - viewport_height)
```

Implementation: apply `scroll_y` as a negative Y translation to the entire
PaintScene before rendering. The paint VM sees pre-translated coordinates.

## Architecture

### Full Pipeline Diagram

```
┌─────────────────────────────────────────────────────────────────┐
│                     Venture Browser (BR01)                       │
│  ┌──────────────────────────────────────────────────────────┐   │
│  │                 Thin Orchestrator Shell                    │   │
│  │  - Win32 message loop          - Navigation state         │   │
│  │  - UI chrome (URL bar, toolbar) - Scroll management       │   │
│  │  - Link hit-testing            - Bookmarks                │   │
│  └──────────────────────────────────────────────────────────┘   │
│                              │                                    │
│                              ▼                                    │
│  ┌────────────────── Pipeline Packages ─────────────────────┐   │
│  │                                                            │   │
│  │  url-parser → tcp-client → frame-extractor                │   │
│  │                  → http1.0-lexer → http1.0-parser         │   │
│  │                      → html-lexer → html-parser           │   │
│  │                          → BrowserRenderTree              │   │
│  │                              → html-to-layout              │   │
│  │                                  → layout-block            │   │
│  │                                      → layout-to-paint     │   │
│  │                                          → paint-vm-direct2d│  │
│  └────────────────────────────────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────────┘
```

Every box in the pipeline is a separate crate. Improving any crate improves
the browser.

### Platform Abstraction

The browser itself has a thin platform layer. The first runnable host targets
macOS so it can be exercised on current development hardware; Windows remains
the intended v0.1 parity target after the interaction model is proven.

Generated native shells MUST share one bridge protocol owned by browser core.
Core decodes Mosaic event names and required values and serializes all chrome
props, typed effects, and errors. macOS, Windows, and Cairo adapters MUST remain
FFI translators and MUST NOT recreate event or JSON policy for their toolkit.

| Platform | Window              | Rendering                                     | Text Measurement           |
|----------|---------------------|-----------------------------------------------|----------------------------|
| Windows  | Win32 CreateWindowExW (next host) | paint-vm-direct2d (P2D06) or paint-vm-gdi (P2D07) | text-native DirectWrite |
| macOS    | Cocoa NSWindow (initial host) | paint-metal + CAMetalLayer              | text-native CoreText |
| Linux    | GTK/X11 (future)    | paint-vm-cairo (P2D08, future)                | text-measure-pango (future) |

### Win32 Window Structure

```
┌─────────────────────────────────────────┐
│ Venture - http://info.cern.ch/          │  ← Window title = page title + URL
├─────────────────────────────────────────┤
│ [Back] [Fwd] [Home] [Reload] │ URL bar │  ← Toolbar + EDIT control
├─────────────────────────────────────────┤
│                                         │
│  World Wide Web                         │  ← Content area (Direct2D render target)
│                                         │
│  The WorldWideWeb (W3) is a wide-area   │    Scrollable via WM_MOUSEWHEEL
│  hypermedia information retrieval        │
│  initiative aiming to give universal     │
│  access to a large universe of           │
│  documents.                              │
│                                         │
│  Everything there is online about W3    │  ← Blue underlined = unvisited link
│  is linked directly or indirectly to    │
│  this document...                       │
│                                         │
├─────────────────────────────────────────┤
│ Done                                    │  ← Status bar: loading / hovered link URL
└─────────────────────────────────────────┘
```

The window is composed of standard Win32 controls:

- **Title bar**: `SetWindowTextW` — updated to show page title and URL.
- **Toolbar**: child `HWND`s — BUTTON controls for Back, Forward, Home, Reload.
- **URL bar**: EDIT control. User presses Enter → navigate.
- **Content area**: owner-drawn region. Venture creates a Direct2D render target
  over this area and paints the PaintScene into it on `WM_PAINT`.
- **Status bar**: STATIC control at the bottom. Shows "Loading...", "Done", or
  the URL of the link under the cursor.

### Loading a Page — Full Sequence

When the user enters a URL or clicks a link, this is everything that happens:

```
User action (Enter key / link click)
  │
  ├─ 1. Push current URL to back_stack, clear forward_stack
  │
  ├─ 2. Show "Loading..." in status bar
  │
  ├─ 3. url_parser::parse(url_string) → ParsedUrl
  │     - Resolve relative URLs against current page base URL
  │
  ├─ 4. http1_0_client::get(parsed_url) → HttpResponse
  │     - Internally: tcp_client::connect → send request → frame_extractor
  │     - Returns: status code, headers, body bytes
  │
  ├─ 5. Check Content-Type header:
  │     - "text/html" → proceed to step 6
  │     - "image/*"   → display standalone image
  │     - other       → show raw text in monospace
  │
  ├─ 6. html_parser::parse_browser_render_tree_with_document_url(
  │         response.body, response.final_url)
  │       → BrowserRenderTree
  │
  ├─ 7. html_render_tree_to_layout(tree, mosaic_theme) → LayoutNode tree
  │     - Apply Mosaic-era font/color defaults
  │     - Annotate links with destination URLs
  │
  ├─ 8. layout_block(layout, viewport_width, measurer) → PositionedNode tree
  │     - Compute x, y, width, height for every node
  │     - Text shaping via text-measure-directwrite
  │
  ├─ 9. layout_to_paint(positioned, device_pixel_ratio) → PaintScene
  │     - Convert layout tree to flat list of paint instructions
  │
  ├─ 10. Store PaintScene + Vec<LinkRegion> for hit-testing
  │
  ├─ 11. InvalidateRect(hwnd) → triggers WM_PAINT
  │      → paint_vm_direct2d::render(scene, render_target)
  │
  └─ 12. Show "Done" in status bar
```

### Link Handling

During `html-to-layout`, each `<a href="...">` retains its resolved destination
in the `html` extension namespace and receives the default unvisited color.
The browser host combines that target with session history to select the final
color and underline style:

- **Unvisited links**: `#0000EE` (blue) with underline
- **Visited links**: `#551A8B` (purple) with underline

Visited URLs are tracked in a `HashSet<String>` for the lifetime of the
session (not persisted in v0.1).

On **WM_MOUSEMOVE**:
1. Hit-test mouse position against link regions
2. If hovering a link: show URL in status bar, set cursor to `IDC_HAND`
3. If not hovering: show "Done" in status bar, set cursor to `IDC_ARROW`

On **WM_LBUTTONDOWN**:
1. Hit-test mouse position against link regions
2. If a link was clicked: resolve relative URL against current page, navigate

### Image Loading

When the HTML parser encounters `<img src="photo.gif">`:

1. The `BrowserRenderTree` contains an image node with resolved `src`, `alt`,
   and authored dimensions.
2. `html-to-layout` carries that resolved resource URL into `ImageContent`.
3. The browser host fetches the image data through the `HtmlImageFetcher`
   boundary.
4. `html-to-paint` uses the repo's `image-codec-gif` or `image-codec-jpeg`
   decoder to convert the fetched bytes into pixels.
5. The pixel data becomes a `PaintImage` instruction in the `PaintScene`.
6. If the image fails to load: render the alt text inside a bordered box
   (the classic "broken image" experience).

For v0.1, images are loaded synchronously (blocking the UI). Asynchronous
image loading is a future enhancement.

Supported formats: **GIF** and **JPEG** (via the `image` crate). BMP is
already implemented in the repo (`image-codec-bmp`) but was rare on the 1993
web.

### Scrolling

- Track `scroll_y: f64` offset, starting at 0.0.
- On `WM_MOUSEWHEEL`: adjust `scroll_y` by delta, clamp to
  `[0, max(0, content_height - viewport_height)]`.
- Apply `scroll_y` as a negative Y translation before rendering — wrap the
  entire PaintScene in a `PaintGroup` with a translate transform.
- Scrollbar: native Win32 scrollbar via `SetScrollInfo` / `WM_VSCROLL`,
  reflecting current scroll position and content height.

### Mosaic-Era Theme Defaults

Venture v0.1 uses styling that matches the original Mosaic look and feel:

```rust
DocumentTheme {
    body_font: "Times New Roman",
    body_font_size: 14.0,
    heading_font: "Times New Roman",
    heading_sizes: [24.0, 20.0, 18.0, 16.0, 14.0, 12.0],  // h1..h6
    heading_bold: true,
    code_font: "Courier New",
    code_font_size: 13.0,
    line_height: 1.4,
    paragraph_spacing: 12.0,
    link_color: "#0000EE",
    visited_link_color: "#551A8B",
    background_color: "#C0C0C0",  // the iconic Mosaic gray
}
```

The gray background (`#C0C0C0`) is the most immediately recognizable Mosaic
trait. Modern browsers default to white, but in 1993 the gray matched the
system window color and felt "native."

### Bookmarks

- **Storage**: `%LOCALAPPDATA%\Venture\bookmarks.json` (Windows),
  `~/Library/Application Support/Venture/bookmarks.json` (macOS), and
  `$XDG_DATA_HOME/venture/bookmarks.json` with an XDG fallback (Unix).
- **Format**: bounded, versioned JSON containing an ordered flat array of
  `{ "title": "...", "url": "..." }` records.
- **UI**: shared generated chrome toggles the current page between Bookmark and
  Remove Bookmark; list/navigation UI remains a later presentation layer over
  the same storage-neutral catalog.
- For v0.1, bookmarks are a **flat list** — no folders or hierarchy.

### View Source

- **Trigger**: Ctrl+U or menu View → Source.
- Shows the raw HTML text of the current page in shared generated chrome and
  may also open a richer platform-owned auxiliary window.
- Implementation: wrap the raw HTML in a synthetic `<pre>` document and run it
  through the same rendering pipeline. The "source" window is just another
  Venture window with a fabricated document.
- The shared core retains the exact response text for a closable Mosaic panel,
  performs auxiliary-document escaping once, and emits a typed
  `open-auxiliary-document` effect. Hosts may own richer window presentation
  but must not refetch, reinterpret, or toolkit-parse the source payload.
- **Copy Source** writes the exact retained response through the shared typed
  clipboard effect, leaves the panel open, and updates shared status. Hosts
  perform only the final clipboard API call.

### Dependencies (Cargo.toml)

```toml
[dependencies]
url-parser             = { path = "../../../packages/rust/url-parser" }
tcp-client             = { path = "../../../packages/rust/tcp-client" }
http-core              = { path = "../../../packages/rust/http-core" }
http1                  = { path = "../../../packages/rust/http1" }
http1-client           = { path = "../../../packages/rust/http1-client" }
coding-adventures-html-parser = { path = "../../../packages/rust/html-parser" }
html-to-layout         = { path = "../../../packages/rust/html-to-layout" }
layout_ir              = { path = "../../../packages/rust/layout-ir" }
layout_block           = { path = "../../../packages/rust/layout-block" }
layout_to_paint        = { path = "../../../packages/rust/layout-to-paint" }
paint_instructions     = { path = "../../../packages/rust/paint-instructions" }
paint_vm_direct2d      = { path = "../../../packages/rust/paint-vm-direct2d" }
text_measure_directwrite = { path = "../../../packages/rust/text-measure-directwrite" }
windows                = { version = "0.58", features = ["..."] }
html-to-paint          = { path = "../../../packages/rust/html-to-paint" }
venture-browser-core   = { path = "../../../packages/rust/venture-browser-core" }
image-codec-gif        = { path = "../../../packages/rust/image-codec-gif" }
image-codec-jpeg       = { path = "../../../packages/rust/image-codec-jpeg" }
```

## Testing Strategy

### Unit Tests

1. **Navigation model** — Verify back/forward/home stack transitions:
   - Navigate A → B → C, then Back → verify current=B, forward=[C]
   - Forward → verify current=C, forward=[]
   - Navigate A → B → C, Back, Navigate D → verify forward stack cleared

2. **Link hit-testing** — Given a known set of `LinkRegion`s and a click
   coordinate, verify the correct link (or no link) is returned.

3. **Scroll offset clamping** — Verify scroll_y stays within bounds:
   - Cannot go negative
   - Cannot exceed `content_height - viewport_height`
   - Content shorter than viewport → scroll_y stays at 0

4. **URL resolution** — Relative URLs resolved correctly against page base:
   - `href="page2.html"` on `http://example.com/dir/page1.html`
     → `http://example.com/dir/page2.html`

5. **Bookmark persistence** — Add/remove bookmarks, verify JSON round-trip.

### Integration Tests

6. **Canned HTML rendering** — Load a known HTML file, run it through the full
   pipeline, verify the resulting `PaintScene` contains expected instructions
   (e.g., text at expected positions, link with expected color).

7. **Live page load** — Load `http://info.cern.ch/` (the first web page, still
   online), verify it renders without panic and produces a non-empty PaintScene.

8. **Image loading** — Load an HTML page with an `<img>` tag, verify the
   PaintScene contains a `PaintImage` instruction with correct dimensions.

### Visual Tests

9. **Screenshot comparison** — Render known pages and compare against reference
   screenshots of original NCSA Mosaic. This is not pixel-perfect matching but
   a qualitative check that the rendering "looks right."

### Manual Test Scenarios

10. **Full navigation flow** — Open Venture, navigate to info.cern.ch, click
    links, use Back/Forward, add a bookmark, view source.

11. **Browsing-context mediation** — Verify `_self`, `_parent`, and `_top`
    retain transactional current navigation while `_blank`, named targets, and
    downloads produce the bounded host effects defined by
    [UI79](./UI79-browsing-context-mediation.md) without changing current
    history.

12. **Client-side image maps** — Verify scaled rectangle, circle, polygon, and
    default `area` regions, first-match overlap ordering, transformed/clipped
    hit testing, accessibility-key activation, and the shared target/download
    behavior defined by [UI80](./UI80-client-side-image-maps.md).

13. **Sequential page focus** — Verify Tab and Shift+Tab traverse positive
    `tabindex` targets before ordinary document order, exclude negative and
    disabled targets, stay within a modal top layer, scroll focused geometry
    into view, and activate focused links/details through the shared policy in
    [UI81](./UI81-sequential-focus-navigation.md).

14. **Authored focus targets** — Verify image-map areas, generic `tabindex`,
    and contenteditable targets join the same order, accessibility projection,
    modal containment, scrolling, and focus-ring policy defined by
    [UI82](./UI82-authored-focus-targets.md).

## Generated web interaction acceptance

The generated HTML and Web Component projects share the host-owned Node
interaction acceptance manifest at
`code/programs/mosaic/venture-browser/host/web/package.json`. Its supported
Node engine range is `^20.19.0 || ^22.12.0 || >=24.0.0`, matching the jsdom
28.1.0 engine contract. Keep jsdom pinned to 28.1.0 and use a jsdom-scoped npm
override to resolve its declared `parse5` dependency to 8.1.1. The override
must remain within jsdom's `^8.0.0` dependency range; parse5 versions through
8.1.0 are affected by GHSA-wp8c-jm64-5g84.

The normal generated-project acceptance flow installs and runs the interaction
test, then audits both the HTML and Web Component projects at high severity.
That audit is a release gate: retries may handle service failures, but a
reported high-severity finding must be fixed in this manifest and verified by
the generated-project audit. React and Electron project builds do not replace
these two web-project audit checks.

## Scope

> **Status note (2026-09-25).** The lists below are Venture v0.1's original
> scope and are kept as that record. Several "future" items have since been
> built: HTML forms, find in page, printing, the macOS host (Metal), and Linux
> hosts through Cairo (Qt, Flutter, Compose). Still not built: JavaScript,
> HTTPS/TLS, CSS beyond the bounded profile, the HTTP cache, tabs and multiple
> windows. What comes next, in order, is
> [BR02 — Venture completion roadmap](BR02-venture-completion-roadmap.md).

### In Scope (Venture v0.1)

- URL bar navigation with Enter key
- Back, Forward, Home, Reload toolbar buttons
- Mosaic-era HTML rendering via the full pipeline
- Vertical scrolling with mouse wheel and scrollbar
- Link clicking with hit-testing and navigation
- Inline images (GIF, JPEG) loaded synchronously
- Unvisited/visited link colors (blue/purple)
- Bookmarks: add, list, click to navigate
- View Source (Ctrl+U)
- Status bar: "Loading..." / "Done" / hovered link URL
- Window title: page title + URL
- Windows platform only (Direct2D primary, GDI fallback)

### Out of Scope (Future Versions)

- Multiple windows or tabs
- Printing
- HTTPS / TLS
- HTML forms (`<form>`, `<input>`)
- JavaScript
- CSS (beyond inline Mosaic-era defaults)
- Download manager
- HTTP cache
- Proxy configuration
- Find in page (Ctrl+F)
- History persistence across sessions (in-memory only for v0.1)
- Asynchronous image loading
- macOS platform layer (Cocoa + Metal)
- Linux platform layer (GTK + Cairo)
