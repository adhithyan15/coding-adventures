# mosaicbook-server

A local development server — the "Storybook" for Mosaic components.

MosaicBook discovers Mosaic components in your project, compiles them on demand
to browser-native backends (HTML, Web Component, React) or a toolchain-free
Paint PNG snapshot, and serves an interactive preview UI in your browser. File
changes are detected automatically and the preview reloads within one second.

For three-file components, populated story fixtures are checked against the
actual `.mil` contract through `mosaic-compile --describe`. An undeclared slot,
wrong JSON type, invalid list element, or value outside a `one-of` set is
reported in the component's `storiesError`; leaving a slot unset remains a
valid story state.

When a component belongs to a Mosaic package, the server also passes an
explicit package search path alongside the owning manifest. Dependency
resolution therefore works the same whether MosaicBook starts at the
repository root, the package tree, or another working directory.

Two authoring forms are discovered:

- **Three-file (UI29)** — `Button.mil` + `Button.mll` + `Button.light.msl`
  inside a Mosaic package.  This is what every component in this repo uses.
  A `.mil` with no sibling `.mll` is skipped (it may be a shared interface
  fragment); the stylesheet prefers `*.light.msl` and falls back to
  `*.dark.msl`.  The owning `mosaic-package.toml` is located automatically and
  passed as `--package-manifest`, which is what lets a layout reference sibling
  components (`Field` referencing `Input`).
- **Legacy single-file** — one `Button.mosaic` containing interface, layout and
  style together.  Still supported; nothing in this repo uses it.

## The Kernel section

A **kernel primitive** such as `HostButton` has no `.mil` package, so there is
nothing to compile. The sidebar's **Kernel** group shows what each one *means*
instead, taken from the recording kit (UI97 brick 3):

- the **outline**: the semantic tree, node by node;
- the **reader transcript**: what a screen reader would say;
- the checker's **findings** (`mosaic-a11y-check`, version 0). "None" means
  version 0 found nothing, not that the primitive is accessible.

Kernel / Text has five stories (plain, empty, 4,096 characters, right to left,
hostile marks) and Kernel / Heading five (levels 1 to 3, outline, empty, 4,096
characters, hostile). A heading's outline line shows its level.

Kernel / Column, Row and Group show reading order, a named group's start and
end, the empty-container finding and the depth and child bounds.

Kernel / Button has four stories: enabled, disabled, long name and hostile
name. No platform draws anything here.

The data is committed under `kernel/`, written by the Rust tool
[`mosaic-kit-dump`](../../../packages/rust/mosaic-kit-dump/README.md) and
embedded in the binary, so it does not depend on `--root`:

```bash
cd code/packages/rust
cargo run --locked -p mosaic-kit-dump -- ../../programs/go/mosaicbook-server/kernel
```

`kernel/roster.kroster` lists every primitive on the Rust roster
(`mosaic_semantics::Primitive::ALL`); `kernel/<Primitive>.kdump` holds its
stories. The crate's drift test fails when the committed files are stale.

`--check` fails when a primitive on the roster has no entry, when a file does
not parse, and when a file is there that nothing on the roster names.

The reader trusts nothing in these files: sizes and counts are capped, a bad
file is a typed error that quotes none of it, the only names opened are built
from the roster, and pages are rendered by `html/template` under a CSP that
allows no script. Invisible and direction-changing characters are shown as
`\u{hex}`.

## What is MosaicBook?

[Storybook](https://storybook.js.org/) is a popular tool for developing UI
components in isolation.  MosaicBook serves the same purpose for the Mosaic
component language: it gives you a sidebar of every component in the project, a
set of named story variants for each component, and a live preview rendered
through each compilation backend.

Phase 1 supports three **Tier 1 browser-native** backends:

| Backend        | Output                     | Preview mechanism                  |
| -------------- | -------------------------- | ---------------------------------- |
| `html`         | HTML fragment              | Embedded in a minimal full page    |
| `webcomponent` | JavaScript Custom Element  | `<script type="module">` + usage tag |
| `react`        | JSX/TSX                    | Babel in-browser transform (unpkg) |

Tier 2 adds `paint`, a fixed-size 400x300 PNG rendered through the repository's
Paint VM. It is a portable visual snapshot, not evidence that any of the five
platform-native backends rendered successfully. Phase 3 native render daemons
remain planned.

## Building

```bash
cd code/programs/go/mosaicbook-server
go build -o mosaicbook-server .
```

## Running

```bash
./mosaicbook-server \
  --root path/to/your/mosaic/project \
  --compiler path/to/mosaic-compile \
  --port 7331
```

Then open `http://localhost:7331` in your browser.

For the non-interactive CI gate, compile every explicit story through the three
browser emitters and Paint, verify Paint emitted a PNG, and exit:

```bash
./mosaicbook-server \
  --check \
  --root ../../../packages/mosaic \
  --compiler ../../../packages/rust/target/release/mosaic-compile \
  --check-degradations ../../../packages/mosaic/mosaicbook-degradations.json \
  --check-workers 4 \
  --check-timeout 10m
```

Check mode first loads the Kernel section (see below), which needs no compiler.

Check mode rejects an empty catalogue, a renderable component without a
`.stories.json` file, an invalid story file or fixture, and any unexpected
emitter compile failure. Known isolation gaps live in the issue-linked
degradation file; a stale exception also fails. The timeout and worker limit
bound the per-PR cost. Pixel-baseline diffs and the five platform-native render
daemons remain tracked by #14013; a Paint PNG does not claim their coverage.

### Flags

| Flag                   | Default          | Description                                     |
| ---------------------- | ---------------- | ----------------------------------------------- |
| `--port`          | `7331`           | TCP port to listen on                           |
| `--root`          | `.` (cwd)        | Directory to scan for Mosaic components        |
| `--compiler`      | `mosaic-compile` | Path (or name on PATH) to the compiler binary   |
| `--check`         | `false`          | Validate the story catalogue and exit           |
| `--check-workers` | CPU count        | Maximum concurrent compiler processes           |
| `--check-timeout` | `10m`            | Overall deadline for check mode                  |
| `--check-degradations` | empty            | Issue-linked expected-degradation JSON           |
| `--package-search-path` | empty           | Extra directories (OS list separator) searched for dependency packages, after each package's own siblings |

To preview the apps, whose packages live under `code/programs/mosaic` while
their dependencies live under `code/packages/mosaic`, name the second tree:

```bash
./mosaicbook-server \
  --root ../../mosaic \
  --compiler ../../../packages/rust/target/release/mosaic-compile \
  --package-search-path ../../../packages/mosaic
```

Without it, VisiCalc, TaskApp, EngramApp and JournalApp each fail with
"dependency package … could not be found". A directory whose absolute path
contains `:` (other than a Windows drive letter's) is refused, because
`mosaic-compile` splits its search path on `:`.

### Security

The server binds to `localhost` only, and every request is additionally
checked against the real `Host`/`Origin`/`Sec-Fetch-Site` headers it
receives (`security.go`) — binding alone doesn't stop a page open in your
browser from a *different* site from reaching this port, nor DNS rebinding.
A request whose `Host` isn't `localhost`/`127.0.0.1`/`::1`, whose `Origin`
(when present) isn't either, or whose `Sec-Fetch-Site` says `cross-site`,
gets a 403 before any route runs. The `Sec-Fetch-Site` check matters
specifically because `GET /preview/...` is loaded via `<iframe src=...>` by
this tool's own browser shell — and a cross-origin iframe *navigation*
carries no `Origin` header at all, so `Sec-Fetch-Site` is what actually
catches a hostile page embedding that same URL. This matters more than it
might for a typical local dev server since `GET /api/degradations` and
`GET /preview/...` each spawn a real `mosaic-compile` subprocess per
request.

## REST API

All endpoints return JSON unless noted.

### `GET /api/stories`

Returns all discovered components and their stories.

```json
{
  "components": [
    {
      "id": "src/Button",
      "title": "Button",
      "source_path": "",
      "stories": [
        { "name": "Default", "fixtures": {} },
        { "name": "Primary", "fixtures": { "label": "Click me" } }
      ]
    }
  ]
}
```

`source_path` is the legacy `.mosaic` file's path. It is empty for a
three-file component, which has no single source file.

### `GET /api/kernel`

The Kernel section's list. `error` is present, one problem a line, when a dump
could not be loaded.

```json
{
  "primitives": [
    { "id": "HostButton", "title": "Button",
      "stories": [{ "id": "enabled", "title": "Enabled" }] }
  ]
}
```

### `GET /kernel/{primitive}/{story}`

One kernel story as an HTML page. An unknown one is a 404 that does not repeat
the request.

### `GET /api/backends`

Returns the list of backends. `rendered` is whether the backend has a live
preview (Tier 1's iframe); `analysis` is whether degradation analysis is
available (see `/api/degradations` below) — the two are independent, since
every native backend supports analysis today with no render daemon built for
any of them yet.

```json
{
  "backends": [
    { "id": "html",         "tier": 1, "rendered": true,  "analysis": false },
    { "id": "webcomponent", "tier": 1, "rendered": true,  "analysis": false },
    { "id": "react",        "tier": 1, "rendered": true,  "analysis": false },
    { "id": "paint",        "tier": 2, "rendered": true,  "analysis": false },
    { "id": "xaml",         "tier": 3, "rendered": false, "analysis": true, "reason": "no render daemon yet..." },
    { "id": "swiftui",      "tier": 3, "rendered": false, "analysis": true, "reason": "no render daemon yet..." },
    { "id": "qt",           "tier": 3, "rendered": false, "analysis": true, "reason": "no render daemon yet..." },
    { "id": "flutter",      "tier": 3, "rendered": false, "analysis": true, "reason": "no render daemon yet..." },
    { "id": "compose",      "tier": 3, "rendered": false, "analysis": true, "reason": "no render daemon yet..." }
  ]
}
```

### `GET /api/degradations/{backend}/{component_id}`

Runs `mosaic-compile pkg` (a package-wide build, distinct from the
single-component invocation `/preview/` uses) at the `permissive` profile and
returns what that backend's native lowering dropped for the given component —
capability degradations (e.g. no native radio-group exclusion) and style
degradations (e.g. `box-shadow` with no XAML equivalent) alike. `{backend}`
must be one of `xaml`, `swiftui`, `qt`, `flutter`, `compose`; Tier-1 backends
have no lowering step to drop from and are rejected with 400.

```json
{
  "available": true,
  "schemaVersion": 1,
  "profile": "permissive",
  "package": "mosaic-pkg-toolkit",
  "backend": "qt",
  "nativeComplete": false,
  "degradations": [
    {
      "code": "property.radio-group-ignored",
      "backend": "qt",
      "component": "Radio",
      "layoutPath": "root.props[3]",
      "primitive": "HostRadio",
      "reason": "the backend does not apply the authored HostRadio group to a native mutual-exclusion mechanism"
    }
  ],
  "styleDegradations": []
}
```

A component with no owning `mosaic-package.toml` returns
`{"available": false, "reason": "..."}` — `mosaic-compile pkg` needs a real
package root, which a standalone component doesn't have.

See `code/specs/UI19-mosaicbook.md` §13 for the full design, including why
this needs no render daemon or platform toolchain.

### `GET /preview/{backend}/{component_id}/{story_name}`

Compiles the component to the requested backend and returns a self-contained
HTML page for iframe display.  The component ID uses forward slashes
(percent-encoded in the URL):

```
GET /preview/html/src%2FButton/Default
```

On compilation error, returns a styled HTML error page (not a 5xx response) so
the iframe remains a useful debugging surface.

### `GET /events`

Server-Sent Events stream.  The browser shell subscribes to this endpoint for
hot-reload notifications.  The server polls `--root` every second and pushes a
message whenever a `.mil`, `.mll`, `.msl`, `.stories.json` or legacy `.mosaic`
file changes:

```
data: {"type":"reload","component_id":"all"}
```

## Story format

Place a `Foo.stories.json` file beside a component's `Foo.mil`, `Foo.mll` and
`Foo.light.msl` (or beside a legacy `Foo.mosaic`) to define named story
variants:

```json
{
  "title": "Button",
  "stories": [
    {
      "name": "Default",
      "fixtures": {}
    },
    {
      "name": "Primary",
      "fixtures": {
        "label": "Submit",
        "variant": "primary"
      }
    }
  ]
}
```

If no `.stories.json` exists, the interactive server shows a single `"Default"`
story with empty fixtures. `--check` fails such a component instead, so every
component in CI has explicit stories.

## Architecture

```
main.go       — flag parsing, server startup, watcher goroutine launch
server.go     — Server struct, HTTP mux, /api/* handlers, SSE machinery
stories.go    — component discovery (three-file + legacy .mosaic),
                .stories.json pairing, title derivation
compiler.go   — mosaic-compile subprocess invocation (single-component mode)
preview.go    — /preview/* handler, backend-specific HTML wrapping
degradations.go — /api/degradations/* handler (mosaic-compile pkg mode)
kernel.go     — bounded reader for the kernel dumps
kernel_page.go — /api/kernel and /kernel/* handlers
kernel/       — committed dumps from mosaic-kit-dump, embedded
security.go   — requireLocalOrigin middleware, wrapping the whole mux
watcher.go    — 1-second polling file watcher
static.go     — embed.FS declaration for static/index.html
static/
  index.html  — single-file browser shell SPA (vanilla HTML/CSS/JS)
```

The binary is self-contained: `static/index.html` is embedded at compile time
via `go:embed`, so no separate asset directory is needed alongside the
executable.

## Narrow screens

Below 640 CSS pixels the sidebar and the preview stack instead of sitting side
by side, and the backend tabs wrap. The kernel pages are one column of wrapping
text. A Go test pins those rules; widths were measured by hand in Chrome at
320, 768 and 1280 pixels, light and dark. That is not the whole PF02
acceptance: zoom, touch and keyboard passes and the component previews at 320
pixels have not been checked.

## Running tests

```bash
go test ./... -v
```

Tests cover story discovery, title derivation, API handlers, and error paths.
The `mosaic-compile` binary is not required for tests. The test binary doubles
as a fake compiler (`fake_compiler_test.go`): its path is passed as the
injected compiler path, so the preview, `--check`, degradation and fixture
paths run a real subprocess on any platform.

## How it fits in the stack

```
.mil/.mll/.msl       ← authored by the developer (+ .stories.json)
      │
      ▼
mosaic-compile        ← Rust binary (code/packages/rust/mosaic-compile/)
      │
      ▼ html / webcomponent / react output, or a Paint PNG
      │
mosaicbook-server     ← this binary
      │
      ▼
browser shell         ← static/index.html (embedded)
```
