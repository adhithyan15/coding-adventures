# UI19 — MosaicBook: Cross-Backend Component Viewer

**Status:** Implemented: Phase 1, Paint previews, the CI story check and the
§13 drop panel. §0 records what was built. Where a later section disagrees
with §0, §0 is right; those sections keep the original design for history and
for the phases not yet built (render daemons, native window embedding).
**Scope:** Local development tool — a Storybook-equivalent that renders Mosaic
components across every compiler backend side-by-side.

---

## 0. As built (updated 2026-10-13, MB-12)

The server is `code/programs/go/mosaicbook-server` (Go). Its README is the
user guide. In brief:

- **Components** are three-file sources: `Foo.mil` + `Foo.mll` +
  `Foo.light.msl` (or `Foo.dark.msl`), with stories in `Foo.stories.json`
  (#14436). The single-file `.mosaic` form is still read, but nothing in the
  repo uses it.
- **Backends.** `html`, `webcomponent` and `react` render in iframes (Tier 1).
  `paint` renders a PNG through the repo's Paint VM (`mosaic-emit-paint`,
  #15055), served as `image/png`, and replaces the planned Cairo and Skia
  backends (Tier 2). The five native backends (`xaml`, `swiftui`, `qt`,
  `flutter`, `compose`) are analysis-only: they show the §13 drop panel,
  with no render daemon yet (Tier 3).
- **Live reload** is Server-Sent Events, not a WebSocket. The browser opens
  `GET /events` and receives `{"type":"reload","component_id":"all"}`. The
  server polls `--root` every second for `.mil`, `.mll`, `.msl`,
  `.stories.json` and `.mosaic` changes.
- **Fixture validation.** Each story's fixture is checked against the slot
  declarations that `mosaic-compile --interface Foo.mil --describe` reports:
  slot names, types, list element types and one-of members.
- **`--check`** compiles every story of every component on `html`,
  `webcomponent`, `react` and `paint`, with `--strict-fixtures`, and exits.
  It fails on:
  - a component with no `.stories.json`, or one with no stories;
  - an invalid fixture;
  - an unexpected compile error;
  - a recorded degradation that no longer happens.

  Expected failures are listed, each with its issue, in
  `code/packages/mosaic/mosaicbook-degradations.json`, passed by
  `--check-degradations`. This file is separate from the per-backend
  `mosaic-degradations.json` that §13 reads.
- **CI.** `.github/workflows/mosaicbook.yml` ("MosaicBook stories", #14688)
  runs `go test` and `--check` over `code/packages/mosaic` on every change to
  Mosaic packages, the `mosaic-*` crates or the server.

---

## 1. Motivation and Goals

The Mosaic compiler currently targets four backends (HTML, WebComponent, React,
Qt) with paint-raster backends (Cairo, Skia) planned. Each backend produces
different output and runs in a different runtime environment. Iterating on a
component requires re-compiling and manually opening the output, with no way to
compare backends at a glance or inject test fixtures interactively.

**MosaicBook** is a local-first development server + browser shell that:

1. **Discovers** all `.mosaic` files in a project tree.
2. **Compiles** each component to every enabled backend on-demand.
3. **Previews** the output in a tabbed or tiled panel — iframes for web
   backends, PNG snapshots for native/paint backends.
4. **Hot-reloads** when source files or fixture files change.
5. **Lets you edit fixtures** in the browser UI without touching source files.

The design mirrors Storybook conceptually, but the transport and rendering
model are necessarily different for native backends.

---

## 2. Glossary

| Term | Definition |
|---|---|
| **Component** | A single `.mosaic` file defining a named component |
| **Story** | A component + a named set of fixture values |
| **Backend** | A compilation target (html, webcomponent, react, qt, cairo, skia) |
| **Preview** | The rendered output of one story on one backend |
| **Fixture** | A JSON object mapping slot names to runtime values |
| **Snapshot** | A PNG image produced by a paint or native backend |
| **Daemon** | A long-running process that owns a native rendering context (Qt, Cairo, Skia) |

---

## 3. Backend Taxonomy

Backends are grouped into three tiers based on how their output is previewed.

### Tier 1 — Browser-native

Output is HTML/JS that runs directly in the browser. Preview is an `<iframe>`.

| Backend | Output | `<iframe>` contents |
|---|---|---|
| `html` | `ComponentName.html` | Direct iframe `src` |
| `webcomponent` | `ComponentName.js` | Inline `<script>` + custom element usage |
| `react` | `ComponentName.tsx` | Vite-served React app in iframe |

The MosaicBook server bundles each Tier-1 output into a self-contained HTML
page and serves it at `/preview/<backend>/<story>`.

### Tier 2 — Paint/raster

The Mosaic VM drives a `PaintScene` renderer (requires `mosaic-emit-paint`, a
planned crate that adds a layout engine on top of `mosaic-vm`). The scene is
passed to `barcode_2d::render_scene_png` (or directly to paint-vm-cairo /
paint-vm-skia). The result is a PNG byte stream sent back to the browser as a
`data:` URL inside an `<img>`.

| Backend | Renderer | System requirement |
|---|---|---|
| `cairo` | `paint-vm-cairo` | `brew install cairo` / `apt install libcairo2-dev` |
| `skia` | `paint-vm-skia` | None (Skia is statically linked) |

> **Note:** Tier 2 requires `mosaic-emit-paint`, which needs a Mosaic layout
> engine (computing pixel positions for Box/Column/Row/Text). This is separate
> work tracked in spec UI22.

### Tier 3 — Compilation-server

Output requires a native runtime that cannot run inside the browser. The
MosaicBook server spawns and manages a **render daemon** for each native
backend. The daemon accepts a render request, produces a PNG snapshot, and
returns it to the server, which proxies it to the browser.

| Backend | Daemon | System requirement |
|---|---|---|
| `qt` | `mosaicbook-qt-daemon` | Qt 6.x installed |

Tier 3 also supports **live native window embedding** (v2 feature, §8) where
the daemon keeps a Qt window alive and streams frame updates over WebSocket.

> **Status note (§13):** none of Tier 3's daemon-backed live rendering is
> built yet — no daemon binary exists in the repo for any backend, `qt`
> included. What *is* built, for `xaml`/`swiftui`/`qt`/`flutter`/`compose`
> alike, is degradation analysis without rendering: §13's drop panel. It
> needs no daemon and no platform runtime, so it works for all five native
> backends on any development machine today, ahead of and independent from
> the render daemons this section describes.

---

## 4. Story Format

Stories are defined by placing a `.stories.json` file alongside a `.mosaic`
file. The two files are paired by name.

```
src/
  TaskBoard.mosaic
  TaskBoard.stories.json
  ProfileCard.mosaic
  ProfileCard.stories.json
```

### 4.1 `.stories.json` Schema

```jsonc
{
  // Optional: override the human-readable display name in the UI.
  "title": "Task Board",

  // Required: at least one story.
  "stories": [
    {
      // Required: unique within this file.
      "name": "Empty",
      // Required: maps slot names to fixture values.
      "fixtures": {}
    },
    {
      "name": "Three tasks",
      "fixtures": {
        "tasks": ["Buy milk", "Walk dog", "Ship it"],
        "title": "Today's tasks"
      }
    },
    {
      "name": "Many tasks",
      "fixtures": {
        "tasks": ["Task 1", "Task 2", "Task 3", "Task 4", "Task 5"],
        "title": "Backlog"
      }
    }
  ]
}
```

If no `.stories.json` exists for a `.mosaic` file, MosaicBook auto-generates a
single story named `"Default"` with an empty fixtures object — showing the
component with no data.

### 4.2 Fixture Value Types

Fixture values must be JSON-compatible and must match the corresponding slot
type declared in the Mosaic source:

| Mosaic slot type | JSON fixture type |
|---|---|
| `text` | `string` |
| `number` | `number` |
| `bool` | `boolean` |
| `image` | `string` (URL) |
| `color` | `string` (`"#rrggbb"` or CSS color) |
| `list<text>` | `["string", ...]` |
| `list<number>` | `[1, 2, 3]` |
| `node` | `string` (rendered as raw HTML in HTML/WC backends, text in native) |

---

## 5. MosaicBook Server

The server is a single-binary local dev server implemented in Go, at
`code/programs/go/mosaicbook-server`. It exposes an HTTP API plus a
Server-Sent Events stream, and serves the browser shell as static assets.

### 5.1 Directory structure

```
.mosaicbook/           ← per-project config (gitignored)
  config.json          ← enabled backends, daemon ports, watch roots
  cache/               ← compiled output cache keyed by (file hash, backend)

code/
  programs/go/mosaicbook/    ← server binary source
  packages/rust/mosaic-emit-react/  ← (existing)
  packages/rust/mosaic-emit-qt/     ← (planned, UI20)
  packages/rust/mosaic-emit-paint/  ← (planned, UI22)
```

### 5.2 REST API

All endpoints return JSON unless documented otherwise.

#### `GET /api/stories`

Returns all discovered components and their stories.

```json
{
  "components": [
    {
      "id": "src/TaskBoard",
      "title": "Task Board",
      "source_path": "src/TaskBoard.mosaic",
      "stories": [
        { "name": "Empty",        "fixtures": {} },
        { "name": "Three tasks",  "fixtures": { "tasks": [...] } }
      ]
    }
  ]
}
```

#### `GET /api/backends`

Returns available backends and their status.

```json
{
  "backends": [
    { "id": "html",          "tier": 1, "available": true  },
    { "id": "webcomponent",  "tier": 1, "available": true  },
    { "id": "react",         "tier": 1, "available": true  },
    { "id": "cairo",         "tier": 2, "available": true  },
    { "id": "skia",          "tier": 2, "available": true  },
    { "id": "qt",            "tier": 3, "available": false, "reason": "Qt daemon not running" }
  ]
}
```

#### `GET /preview/{backend}/{component_id}/{story_name}`

For **Tier 1** backends: returns a self-contained HTML page for iframe display.

For **Tier 2** and **Tier 3** backends: returns an HTML page containing a
single `<img>` whose `src` is a data URL embedding the PNG snapshot.

Query parameters:
- `fixtures` — URL-encoded JSON object overriding story fixtures (for the live
  fixture editor, §6.3).
- `width`, `height` — viewport hint for native backends (default: `400×300`).

#### `POST /api/render`

For Tier 2/3 backends — explicitly request a render to PNG.

Request body:
```json
{
  "component_id": "src/TaskBoard",
  "story_name": "Three tasks",
  "backend": "cairo",
  "fixtures": { "tasks": ["Buy milk", "Walk dog"] },
  "width": 400,
  "height": 300
}
```

Response:
```json
{
  "format": "png",
  "data": "<base64-encoded PNG>",
  "render_time_ms": 42,
  "backend_version": "cairo 1.18.4"
}
```

#### `GET /events` (Server-Sent Events)

Clients open an `EventSource` on `/events` and receive push notifications as
`text/event-stream`. As built, only `reload` is sent, for every component at
once:

```json
{ "type": "reload", "component_id": "all" }
```

The original design used a WebSocket at `/ws` and also planned `error`,
`daemon_up` and `daemon_down` messages for the render daemons (§7). Those
would be new SSE event types if the daemons are built.

---

## 6. Browser Shell (MosaicBook UI)

The shell is a single-page web application served by the MosaicBook server.
It is implemented with plain TypeScript + minimal dependencies (no React
dependency for the shell itself — the shell must bootstrap before any backend
is available).

### 6.1 Layout

```
┌─────────────────────────────────────────────────────────────────────┐
│  MosaicBook                                   🔴 Qt  🟢 Cairo  🟢 Skia │
├─────────────────┬───────────────────────────────────────────────────┤
│                 │  Backend selector:                                 │
│  📄 TaskBoard   │  [HTML] [WebComponent] [React/TSX] [Cairo] [Qt]    │
│    ● Empty      │─────────────────────────────────────────────────── │
│    ● 3 tasks    │  Story: "Three tasks"              [Edit fixtures] │
│    ● Many       │─────────────────────────────────────────────────── │
│                 │                                                     │
│  📄 ProfileCard │  ┌──────────────┐ ┌───────────────┐ ┌───────────┐ │
│    ● Default    │  │ HTML         │ │ WebComponent  │ │ React/TSX │ │
│                 │  │  <iframe>    │ │  <iframe>     │ │  <iframe> │ │
│                 │  │             │ │              │ │           │ │
│                 │  └──────────────┘ └───────────────┘ └───────────┘ │
│                 │  ┌──────────────┐ ┌───────────────┐               │
│                 │  │ Cairo        │ │ Qt            │               │
│                 │  │  [PNG img]   │ │  [PNG img]    │               │
│                 │  │             │ │              │               │
│                 │  └──────────────┘ └───────────────┘               │
└─────────────────┴───────────────────────────────────────────────────┘
```

### 6.2 Story browser (left panel)

- Lists all components and their stories discovered by the server.
- Live-updates via the WebSocket when files change.
- Clicking a story makes it the active story and triggers compilation for all
  enabled backends.
- Shows a ⚠️ badge when a component has a parse/compile error.

### 6.3 Fixture editor (modal)

Clicking **"Edit fixtures"** opens a JSON editor pre-populated with the current
story's fixtures. Changes are applied immediately (debounced 300 ms) — the
server re-renders all backends with the new fixture values and the previews
update. Changes are **not** written back to `.stories.json` unless the user
explicitly saves (separate "Save to stories file" button).

### 6.4 Backend selector (tabs)

Each backend appears as a tab. Tabs are ordered: HTML → WebComponent → React →
Cairo → Skia → Qt.

- Unavailable backends (§5.2) appear greyed-out.
- In **tiled mode** all available backends are shown in a grid.
- In **focused mode** one backend fills the full preview area.
- Toggle between modes with a keyboard shortcut (`T`).

### 6.5 Preview panes

**Tier 1 (iframe):**
```html
<iframe
  src="/preview/html/src%2FTaskBoard/Three+tasks"
  sandbox="allow-scripts allow-same-origin"
  loading="lazy"
/>
```

The iframe `src` is replaced whenever the story or fixtures change. A loading
spinner is shown during compilation.

**Tier 2 / Tier 3 (image):**
```html
<img
  src="data:image/png;base64,<...>"
  alt="Cairo render of TaskBoard — Three tasks"
/>
```

The image is replaced when the server sends a new snapshot via WebSocket.

### 6.6 Keyboard shortcuts

| Key | Action |
|---|---|
| `T` | Toggle tiled / focused mode |
| `↑` / `↓` | Previous / next story |
| `1`–`6` | Jump to backend by index |
| `R` | Force re-render all backends |
| `E` | Open fixture editor |
| `Escape` | Close fixture editor |

---

## 7. Native Render Daemon Protocol (Tier 3)

The render daemon is a long-running process that holds a native rendering
context. It accepts render requests over a Unix domain socket (on macOS/Linux)
or a named pipe (on Windows).

### 7.1 Qt daemon (`mosaicbook-qt-daemon`)

The Qt daemon runs a `QGuiApplication` with an offscreen `QQuickView`. On each
render request it:

1. Receives the QML source compiled by `mosaic-emit-qt`.
2. Loads the QML into the offscreen `QQuickView`.
3. Sets fixture values as QML context properties.
4. Calls `QQuickWindow::grabWindow()` to capture a PNG.
5. Sends the PNG bytes back over the socket.

The daemon keeps the `QQuickView` alive between requests to avoid cold-start
overhead. QML is reloaded only when the source changes (compared by hash).

#### Socket message format

Messages are length-prefixed JSON + optional binary payload:

```
[4-byte big-endian length][JSON payload][optional binary]
```

**Request:**
```json
{
  "type": "render",
  "qml": "import QtQuick 2.15; Rectangle { ... }",
  "fixtures": { "tasks": ["a", "b"] },
  "width": 400,
  "height": 300
}
```

**Response:**
```json
{
  "type": "render_ok",
  "format": "png",
  "width": 400,
  "height": 300,
  "render_time_ms": 18
}
```
Followed immediately by `width * height * 4` raw bytes (RGBA) **or** a
PNG-encoded payload (controlled by the request's `"format"` field).

**Error response:**
```json
{
  "type": "render_error",
  "message": "QML parse error at line 3: unknown type"
}
```

### 7.2 Daemon lifecycle

The MosaicBook server:
1. Attempts to connect to the daemon socket on startup.
2. If not running, spawns the daemon as a child process.
3. Monitors the daemon via a heartbeat request every 5 seconds.
4. If the daemon exits, marks the Qt backend as unavailable and notifies
   connected browsers via WebSocket.
5. Provides a "Restart daemon" button in the browser shell.

### 7.3 Cairo / Skia daemons (Tier 2)

Cairo and Skia rendering is synchronous and runs in-process in the MosaicBook
server (no daemon needed). The server calls `barcode_2d::render_scene_png` (or
the planned `mosaic_emit_paint::render_png`) directly and returns the PNG.

---

## 8. Native Window Embedding (v2)

Instead of PNG snapshots, v2 allows embedding a live native Qt window inside
the browser shell. This enables real mouse/keyboard interaction with the
rendered component.

### 8.0 Native macOS Button host pilot (#24363)

MosaicBook Native is a standalone macOS pilot for platform interaction. It
builds a local app bundle from the generated SwiftUI toolkit Button and its
authored story catalogue. Selecting a story mounts that control with the
story's typed fixture values in a native window. The host exposes the control's
platform accessibility role, label, disabled state, and generated identifier.
An in-window action count and last event report what the generated control
actually dispatches.

Primary must expose a Button labeled Primary and dispatch a single `onClick`
on a click. Disabled must expose the disabled state and dispatch zero actions
when clicked. The shipped pilot supports inspection using standard macOS
accessibility tools. A reusable test driver and control on additional platform
runtimes remain follow-up work.

The pilot also ships paired enabled and disabled cases. `Native Default` and
`Native Disabled` use one authored Mosaic component whose layout uses
`HostButton` directly with
the label, disabled state and `onClick` event forwarded from its interface; it
passes no `.msl` stylesheet and uses the SwiftUI host's default appearance.
`Branded` and `Branded Disabled` use the toolkit `Button` with its standard
branded styling. The native and branded cases share the `Save` label and
expose the same accessible Button role, enabled or disabled state, and action
behavior. The catalogue keeps `Primary` and `Disabled` intact. The app build
generates both components with the same
SwiftUI backend and package search path, and the packaged `--verify-bundle`
check validates the native-default and branded story data in addition to the
original Primary and Disabled cases.

#### macOS developer preview releases (#24368)

The first release artifact is an Apple Silicon app bundle for macOS 14 or
later, containing the generated SwiftUI toolkit Button and its authored
stories. The bundle metadata records the candidate version. The ZIP stores
the source commit, version, target, signature status and SHA-256 of each
bundled file. A separate `SHA256SUMS` records the ZIP digest. Archive entry
ordering, timestamps and file modes are fixed for identical input bytes.

A PR may build and verify the package with read-only credentials. A fresh
macOS job checks the downloaded archive against both levels of checksums,
verifies the ad hoc signature and architecture, and runs the extracted
app executable's catalogue check. This covers the packaged executable and
its enabled and disabled story data. Native Button actions and accessibility
remain an acceptance run of the extracted app.

An explicit workflow dispatch from main may create a draft GitHub prerelease
using a preview version and the exact reviewed main commit. A separate write
job uses the verified ZIP digest and creates the version tag atomically at
that commit before creating the draft. The draft identifies the bundle as
ad hoc signed and not notarized. Promotion requires the downloaded-artifact
acceptance evidence and an appropriate Developer ID signing and notarization
path for public distribution.

### 8.1 Electron shell

In v2, MosaicBook is wrapped in an **Electron** application. Electron gives
access to Node.js APIs and the ability to host native windows.

On macOS, the Qt window's `NSView` is reparented into the Electron `BrowserWindow`'s
`WKWebView` using the `nativeWindowHandle()` API.

On Linux, XEmbed protocol (`_XEMBED` X11 atoms) is used.

On Windows, the Qt HWND is re-parented into the Electron window.

### 8.2 Frame streaming fallback

For platforms where window reparenting is not feasible, the daemon can stream
frames over WebSocket at a configurable FPS (default: 30):

```json
{ "type": "frame_start", "backend": "qt", "width": 400, "height": 300, "fps": 30 }
```

Followed by a binary WebSocket frame per rendered frame (raw RGBA or JPEG for
bandwidth efficiency).

### 8.3 Input forwarding

Mouse and keyboard events from the browser are forwarded to the daemon via
WebSocket:

```json
{ "type": "mouse_move", "x": 120, "y": 85 }
{ "type": "mouse_down", "button": "left", "x": 120, "y": 85 }
{ "type": "key_down",   "key": "Enter" }
```

---

## 9. Configuration

`.mosaicbook/config.json`:

```json
{
  "version": 1,
  "watch_roots": ["src", "components"],
  "backends": {
    "html":         { "enabled": true },
    "webcomponent": { "enabled": true },
    "react":        { "enabled": true },
    "cairo":        { "enabled": true },
    "skia":         { "enabled": true },
    "qt": {
      "enabled": true,
      "daemon_binary": "mosaicbook-qt-daemon",
      "socket_path": "/tmp/mosaicbook-qt.sock",
      "startup_timeout_ms": 5000
    }
  },
  "server": {
    "port": 7743,
    "open_browser": true
  },
  "preview": {
    "default_width": 400,
    "default_height": 300,
    "default_mode": "tiled"
  }
}
```

---

## 10. Implementation Layers and Milestones

### Phase 1 — Tier 1 server (browser backends only)

Deliverables:
- `mosaicbook-server` binary (Go or Rust) with file watching + HTTP server
- REST API: `/api/stories`, `/api/backends`, `/preview/{backend}/{component}/{story}`
- Browser shell: story browser, iframe preview, backend tabs, hot-reload via WS
- Supported backends: `html`, `webcomponent`, `react`

### Phase 2 — Tier 2 (paint backends)

Deliverables:
- `mosaic-emit-paint` crate (spec UI22): Mosaic → layout → PaintScene
- `/api/render` endpoint for Cairo and Skia
- PNG snapshot display in the browser shell
- Requires merging spec UI22 (layout engine)

### Phase 3 — Tier 3 daemon (Qt)

Deliverables:
- `mosaic-emit-qt` crate (spec UI20): Mosaic → QML
- `mosaicbook-qt-daemon` binary (C++ or Rust + Qt bindings)
- Daemon lifecycle management in the server
- PNG snapshot display + daemon status indicator in the shell

### Phase 4 — Native window embedding (Electron)

Deliverables:
- Electron wrapper for the browser shell
- NSView / XEmbed / HWND reparenting
- Input forwarding protocol
- Frame streaming fallback

---

## 11. Security Considerations

- The MosaicBook server binds to `localhost` only and is not exposed to the
  network. Binding alone doesn't stop a page open in the developer's own
  browser — from any site, if it can reach this port — from issuing
  requests here, nor DNS rebinding; `requireLocalOrigin`
  (`code/programs/go/mosaicbook-server/security.go`, #13178) wraps the
  whole server and rejects any request whose `Host`, and — when present —
  `Origin`, don't name `localhost`/`127.0.0.1`/`::1`, and rejects
  `Sec-Fetch-Site: cross-site` unconditionally — needed because
  `GET /preview/...` (§4) is designed to be loaded via `<iframe src=...>`,
  and a cross-origin iframe *navigation* carries no `Origin` header at all,
  so `Sec-Fetch-Site` (sent by every modern browser on every request type,
  unlike `Origin`) is what actually catches a hostile page embedding that
  URL. This matters more than it would for a typical local-only tool since
  §13's `GET /api/degradations` and `GET /preview/...` each spawn a real
  `mosaic-compile` subprocess per request.
- Story fixture values from `.stories.json` and the fixture editor are
  HTML-escaped by the backend renderers before embedding in HTML/JSX output.
- The daemon socket is mode `0600` and accessible only to the current user.
- QML loaded by the Qt daemon is compiled from Mosaic source — user-controlled
  identifiers (component names, slot names) are constrained to identifier syntax
  by `mosaic-analyzer` before reaching the QML emitter.
- The fixture editor sends fixture values to the server; the server validates
  that they match the declared slot types before passing them to the compiler.

---

## 12. Non-Goals (v1)

- **Multi-user / network serving**: MosaicBook is a local dev tool only.
- **Publishing stories**: No Storybook-compatible static export format (yet).
- **Accessibility testing**: No a11y audit integration in v1.
- **Visual regression testing**: No snapshot diffing in v1 (planned for v2).
- **TypeScript compilation for React preview**: v1 uses Vite's built-in TSX
  transform; no custom Babel/esbuild pipeline.

---

## 13. Native-Backend Drop Panel (#12027, delivered)

Issue [#12027](https://github.com/adhithyan15/coding-adventures/issues/12027)
asked for two things "rather than four broken panes": real XAML snapshots
(§7/§8's Tier 3 daemon model, not yet built — no render daemon exists for
any backend, including `qt`) and a per-backend "what got dropped" panel,
which needs no platform runtime and works identically for every native
backend on any machine. This section documents the second half, delivered
first because it is immediately useful everywhere and unblocks nothing else.

### 13.1 Why this doesn't wait for a render daemon

`nativeComplete: true, degradations: []` in a `mosaic-degradations.json`
report is computed by
[`mosaic-package-artifact-builder::analyze_package_degradations`](../packages/rust/mosaic-package-artifact-builder/src/lib.rs)
— pure static analysis over the composed component IR, no `dotnet build`,
no Qt/JVM/Flutter toolchain, no window to launch. Every native backend
(`xaml`, `swiftui`, `qt`, `flutter`, `compose`) already produces this report
as a side effect of `mosaic-compile pkg`. MosaicBook's existing
per-component-compile path (`compiler.go`) doesn't reach it — it invokes
`mosaic-compile` in single-component mode
(`--interface/--layout/--style/--backend/--output`), never the `pkg`
subcommand that runs the package-wide degradation analysis and writes
`mosaic-degradations.json`. The drop panel adds that second invocation
path alongside the first, not in place of it.

### 13.2 Server: `GET /api/degradations/{backend}/{component_id}`

- `{backend}` must be one of the five native backends
  (`xaml|swiftui|qt|flutter|compose`); anything else — including the three
  Tier-1 backends, which have no style-lowering step to drop from — is a
  400.
- `{component_id}` is resolved against the same component catalogue
  `/api/stories` and `/preview/...` already use.
- A component with no owning `mosaic-package.toml` (`Component.ManifestPath
  == ""`) returns `{"available": false, "reason": "..."}` rather than
  attempting a build — `mosaic-compile pkg` requires a real package root,
  and a standalone component has none.
- Otherwise the server runs, as a subprocess (no shell — same `os/exec`
  argv-list posture as `compiler.go`'s existing invocation):

  ```
  mosaic-compile pkg <package_root> --backend <backend> \
      --output <temp_dir> --profile permissive
  ```

  `<package_root>` is `filepath.Dir(component.ManifestPath)`. `--profile
  permissive` (not `native-complete`) is deliberate: the panel's whole
  purpose is to *show* drops, so the request must never fail just because
  drops exist — it should fail only on a genuine compile error, exactly
  the same distinction `permissive` vs `native-complete` already draws
  everywhere else in the toolchain (see `code/specs/mosaic-emit-xaml.md`
  and the `mosaic-package-artifact-builder` doc comments).
  `--emit-project` is intentionally omitted — the panel needs the analysis,
  not a buildable project shell, so this stays fast and has no `dotnet`/
  Qt/Gradle/Flutter dependency even for backends whose toolchain isn't
  installed on the current machine.
- The server reads `<temp_dir>/<backend>/mosaic-degradations.json`
  (written unconditionally by `build_package_with_profile_runtime_and_tokens`
  regardless of profile), parses it, filters `degradations` and
  `styleDegradations` down to entries whose `component` field is either the
  requested component's PascalCase name or `"*"` (the package-wide marker
  used by degradations like `runtime.library-not-bundled`), and returns the
  filtered `DegradationReport` as JSON. The temp directory is removed
  before the handler returns.
- Response schema (mirrors the Rust `DegradationReport`/`Degradation`
  structs' `camelCase` JSON exactly, so the frontend and any future tooling
  can share one mental model with the CLI's own report):

  ```json
  {
    "available": true,
    "schemaVersion": 1,
    "profile": "permissive",
    "package": "mosaic-pkg-toolkit",
    "backend": "swiftui",
    "nativeComplete": false,
    "degradations": [
      {
        "code": "property.radio-group-ignored",
        "backend": "swiftui",
        "component": "Radio",
        "layoutPath": "$",
        "reason": "SwiftUI has no native radio-group primitive..."
      }
    ],
    "styleDegradations": []
  }
  ```

### 13.3 Frontend: native backends get the panel, not the iframe

Five new backend tabs (`xaml`, `swiftui`, `qt`, `flutter`, `compose`) are
added alongside the existing three. Selecting one hides `#preview-frame`
(there is nothing to embed — no daemon renders a native backend to HTML/PNG
yet) and shows a new `#drop-panel` element instead, populated by
`GET /api/degradations/...`. Tier-1 tabs are unaffected — `loadPreview()`
branches on whether the selected backend is in the native set, and every
existing iframe-embedding behavior for `html`/`webcomponent`/`react` is
unchanged.

### 13.4 What's still open

The XAML snapshot half of #12027 — compile → `dotnet build` → launch →
`PrintWindow(..., PW_RENDERFULLCONTENT)` → PNG — is unbuilt and unrelated
to this section beyond sharing the same issue. It needs the short-output-
path handling and `PW_RENDERFULLCONTENT` gotchas #12027 itself documents,
and is deliberately scoped as a separate follow-up rather than bundled
here.
