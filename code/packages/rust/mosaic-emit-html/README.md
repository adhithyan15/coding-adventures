# mosaic-emit-html

Pure HTML static snapshot backend for the Mosaic compiler.

In `--emit-project` mode, the generated runtime hydrates ordinary `{{slot}}`
markers as escaped text. Typed node-slot `{{{slot}}}` markers accept either an
actual DOM `Node`, which is moved into the stable `HostSurface` mount point, or
trusted host-owned markup. The raw string form is reserved for composition
seams; application data should remain in ordinary escaped slots.

## What it does

`mosaic-emit-html` takes a Mosaic component IR (produced by `mosaic-analyzer`)
and emits a complete, standalone `<!DOCTYPE html>` file with no JavaScript,
no runtime dependency, and fully inlined CSS. Slot values are resolved from an
optional JSON fixture file provided at compile time.

## How it fits in the stack

```text
.mosaic source + optional fixture.json + optional styles.css
        │
        ▼
mosaic-analyzer  →  MosaicFile (IR)
        │
        ▼
MosaicVM  (drives MosaicRenderer callbacks)
        │
        ▼
HtmlRenderer  →  MyComponent.html
```

## Usage

```rust
use mosaic_emit_html::HtmlRenderer;
use mosaic_vm::MosaicVM;
use mosaic_analyzer::analyze;
use serde_json::json;

// Fixture values for slots — resolved at compile time.
let fixtures = json!({
    "display-name": "Jane Doe",
    "avatar-url": "https://example.com/avatar.png",
    "visible": true,
    "items": ["Alpha", "Beta", "Gamma"]
}).as_object().cloned().unwrap();

// Optional CSS to inline in the <style> block.
let css = std::fs::read_to_string("styles.css").ok();

let renderer = HtmlRenderer::new(fixtures, css);

let file = analyze(std::fs::read_to_string("ProfileCard.mosaic").unwrap().as_str()).unwrap();
let vm = MosaicVM::new(file);
let result = vm.run(renderer).unwrap();

std::fs::write("ProfileCard.html", &result.output).unwrap();
println!("Written to ProfileCard.html");
```

## Fixture file format

```json
{
  "display-name": "Jane Doe",
  "count": 42,
  "visible": true,
  "items": ["Alpha", "Beta", "Gamma"]
}
```

| JSON type | Slot type                        |
|-----------|----------------------------------|
| `string`  | `text`, `image`, `color` slots   |
| `number`  | `number` slots                   |
| `boolean` | `bool` slots                     |
| `array`   | `list<T>` slots                  |

Slots absent from the fixture render as `[slot: name]` placeholders.

### Static Button stories

The HTML compiler applies supplied `HostButton` label, accessible-name, and
disabled fixtures to the static story fragment. A hosted HTML project keeps
the bindings so its host can update the Button after startup.

### UI49 `one-of` style states

The three-file pipeline treats HTML as a static snapshot. Call
`pipeline::from_pipeline_with_slot_values` with authored `.mil` slot names and
their snapshot values to bake matching slot-owned mosstyle states into the
inline style. Missing values and values outside the slot's declared `one-of`
set keep the base style. When several axes are present, their state properties
compose in `.mil` declaration order.

Package output and `--emit-project` use the first legal value of each `one-of`
slot. That is the same deterministic sample written to the generated shell's
fallback props, so its visible value and baked appearance cannot disagree.
Built-in hover, pressed, focus, and structural states are not baked into a
static snapshot.

## Example output

```html
<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <title>Profile Card</title>
  <style>
    *, *::before, *::after { box-sizing: border-box; }
    body { margin: 0; font-family: sans-serif; }
  </style>
</head>
<body>
<div style="display:flex;flex-direction:column">
<span>Jane Doe</span>
</div>
</body>
</html>
```

## Primitive → HTML mapping

| Mosaic               | HTML element                                          |
|----------------------|-------------------------------------------------------|
| Box                  | `<div>`                                               |
| Column               | `<div style="display:flex;flex-direction:column">`    |
| Row                  | `<div style="display:flex;flex-direction:row">`       |
| Text                 | `<span>text content</span>`                           |
| Image                | `<img src="…" alt="…">`                              |
| Spacer               | `<div style="flex:1">`                                |
| Scroll               | `<div style="overflow:auto">`                         |
| Divider              | `<hr>`                                                |
| Stack                | `<div style="position:relative">`                     |
| Icon                 | `<span class="icon">`                                 |
| Grid                 | `<table>` with fixture-driven `<thead>`/`<tbody>`     |
| Input (compatibility)| `<input type="text">` or `<textarea>`                 |
| HostInput (UI29)     | `<input type="text" value="{{value}}">`; `<textarea>{{value}}</textarea>` with `multiline: true` (commit marker keyed `data-commit-key="mod+Enter"`) |
| HostButton (UI29)    | `<button>{{label}}</button>`                          |
| HostSlider (UI29)    | `<input type="range" value="{{value}}">`            |
| HostScroll (UI29)    | `<div style="overflow-y:auto; overflow-x:hidden">` — the axis (UI61) |
| HostTable (UI29)     | `<table>` with `<colgroup>`/`<thead>`/`<tbody>`/`<tfoot>` |
| HostNavigationSplit (UI29-6) | flex wrapper with named `<nav>` pane and `<section>` detail region |
| If / Else (UI29)     | `<!-- mosaic-if when="..." -->` comment markers       |
| For (UI29)           | `<!-- mosaic-for each="..." as="..." -->` comment markers |

### Event hydration markers

The HTML backend remains script-free. Host primitives that declare events keep
their event names as neutral `data-*` markers so a downstream hydrator can
attach listeners without parsing Mosaic source files:

- `HostButton` with `onClick` or `onTap` emits `data-on-click`.
- `Input` or `HostInput` with `onChange`, `onCommit`, or `onCancel` emits
  `data-on-change`, `data-on-commit`, or `data-on-cancel`. A commit fires on
  Enter unless the field also carries `data-commit-key="mod+Enter"`: a
  `multiline: true` field, where Enter is a line break, commits on Ctrl+Enter
  (Windows, Linux) or Cmd+Enter (macOS) instead (UI25 §4). A hydrator binds it
  as `event.key === "Enter" && (event.ctrlKey || event.metaKey)`; the
  generated `main.js` does exactly that.
- `HostSlider` with `onChange` or `onCommit` emits `data-on-change` or
  `data-on-commit` while retaining native range semantics.

### The `If` / `For` static-HTML compromise

HTML has no runtime conditional or loop construct. The pipeline emitter
lowers `If` and `For` to **machine-readable HTML comment markers**
carrying the original `when:` / `each:` / `as:` / `index:` source text,
entity-escaped like any attribute value. A downstream template engine (Handlebars, Mustache, Jinja
with minor config, the host's own renderer, …) walks the fragment and
resolves them at render time.

For literal `when: true` / `when: false`, the emitter folds the
conditional at compile time: just the chosen branch lands in the
output, no markers. A future "Mosaic HTML runtime" PR could replace
the marker format with a small JS shim that expands them client-side;
the marker format is neutral about what resolves it.

### What authored text can and cannot do (#22266)

Every string an author writes, and every story fixture, ends up as text. It
can never become markup, an attribute, a marker comment, or a runtime
placeholder:

- String literals pass through `escape_html_text` or `escape_html_attr`.
  Both escape `& < > " '` and also `{ }`, the runtime template's own syntax.
  The literal `"{{{title}}}"` is shown as those braces and is never
  substituted.
- In `--emit-project` mode, `main.js` gets its template from the emitter as a
  JSON string. It does not read `root.innerHTML` back: the browser would
  decode `&#123;` to `{` there and undo the escaping.
- `when:` / `each:` marker values are entity-escaped like any attribute
  value. The runtime decodes them before evaluating, and evaluation only
  reads values; it never runs code.
- Where an attribute needs a runtime binding (`Path` coordinates, drag
  keys), an expression must be a plain data path such as `row.x` or
  `col[1]`. Anything else is refused at compile time.

`tests/hostile_literals.rs` enforces this through the public entry point
with a CWE-mapped payload corpus. See its module documentation for the
oracles and their negative controls.

## Use cases

- **Design reviews** — share rendered snapshots without a dev server.
- **Screenshot tests** — feed to headless Chrome / Playwright.
- **Static documentation** — embed in generated docs.
- **e2e test fixtures** — stable reference HTML for integration tests.

## Product acceptance

`tests/task_app_shell_snapshot.rs` compiles TaskApp/Trestle's own three-file
sources after resolving its Mosaic package dependencies. It verifies that the
List composer, repeated task-row template, and toolkit SegmentedControl view
switch survive static HTML lowering. The gate is structural: event markers are
required to say which interactions were dropped, and no interactive-host or
release-artifact coverage is implied.
