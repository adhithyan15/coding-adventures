# Changelog

## 2026-12-25 (Security: jsdom no longer runs markup scripts in tests)

- Emitted `vite.config.ts` sets
  `test.environmentOptions.jsdom.runScripts` to `"outside-only"`. The emitted
  `npm test` runs `vitest --environment jsdom`, whose default is
  `"dangerously"`: markup scripts and `on*` handlers would run in a DOM that is
  not a sandbox. The file also gains `/// <reference types="vitest/config" />`
  so `tsc` accepts the `test` key.

## 2026-12-25 (patched vite pin, GHSA-p4f5-76q4-ffq7)

- Emitted projects pin `vite` 7.3.8 instead of 7.3.7. GHSA-p4f5-76q4-ffq7
  (critical) allows remote code execution through a Vite dev server that is
  exposed to the network; 7.3.8 is the patched release on the 7.x line. Its
  dependency list is identical to 7.3.7's.

## 2026-12-25 (patched jsdom pin)

- Emitted projects pin `jsdom` 31.3.0 instead of 25.0.1. jsdom 25 resolves
  `parse5` 7.x, affected by GHSA-wp8c-jm64-5g84; jsdom 31.3.0 brings 8.1.1.
- Emitted `engines.node` moves from `>=20.19.0` to
  `^22.22.2 || ^24.15.0 || >=26.0.0`, the range jsdom 31 supports.

## 2026-10-24 (patched vite and vitest pins)

- **Emitted projects pin `vite` 7.3.7 and `vitest` 4.1.12.** `EmitOptions::default().pinned_vite` moves from 7.3.6, which GHSA-587h-7wmj-h5pm, GHSA-698v-4r3x-3vcv, GHSA-r825-w8mm-5pxw, GHSA-rq7h-c2jc-7f22 and GHSA-9jrq-w75r-8gcw cover (fixed in 7.3.7). The project `package.json` moves `vitest` from 3.2.7 to 4.1.12: vitest 3.x pulls `@vitest/mocker` 3.x, and GHSA-82fw-gwwq-j7x9 / GHSA-qxg6-89mg-rqv8 have no fix in that line. The `vitest run --environment jsdom` script is unchanged; vitest 4 accepts vite `^6 || ^7 || ^8`.

## 2026-10-19 (slot-bound number placeholder)

- **`HostNumberInput ( placeholder : slot: x )` reaches the field (EM-14).** The number field read `placeholder` with a string-literal-only lookup, so `mosaic-pkg-toolkit`'s `NumberInput` emitted no placeholder at all, and the degradation report said nothing. It now uses `push_text_field_placeholder`, as `HostInput` does: a literal is `placeholder="..."`, a slot is `placeholder={x}`, and a `For` binding or expression passes through. A name that is not a JavaScript identifier is an `UnsafeSlotName` error.

## 2026-10-19 (Text-area commit on Ctrl/Cmd+Enter)

- **A `<textarea>` commits on Ctrl+Enter or Cmd+Enter (UI25 §4).** `HostInput` and the legacy `Input` share `commit_key_branch`: a multiline field's `onKeyDown` checks `e.key === "Enter" && (e.ctrlKey || e.metaKey)` and calls `preventDefault()`; a single-line field keeps bare Enter. A text-payload commit carries `e.currentTarget.value`, as the single-line one does.
- **Fixed: the legacy multiline `Input` committed on every line break.** It kept its bare-Enter branch on a `<textarea>`, so each Enter both inserted a newline and dispatched `onCommit`.

## 2026-10-19 (slot-bound placeholder)

- **`placeholder : slot: x` reaches the field.** `HostInput` and the legacy `Input` read `placeholder` with a string-literal-only lookup, so a bound placeholder (every toolkit `Input`, the note-type editor's fields, the SPICE netlist editor) emitted no attribute at all, and the degradation report said nothing. Both paths, on `<input>` and `<textarea>`, now share `push_text_field_placeholder`: a literal is `placeholder="..."` (expression form when it needs escaping), a slot is `placeholder={x}`, and a `For` binding or expression passes through as `a11y-label` does. A slot or binding name that is not a JavaScript identifier is an `UnsafeSlotName` error.
  - `push_text_field_aria_label` and the new helper are both `push_text_field_text_attr`, so a text-valued attribute has one lowering.

## 2026-10-19 (HostInput multiline)

- **`HostInput ( multiline : true )` is a `<textarea>` (#15930).** React always drew a one-line `<input type="text">` for `HostInput` and ignored the keyword, on the theory that a userland `MultilineInput` would own text areas. None could: a text area cannot be composed from single-line fields. UI29-3 had already counted on HostInput's `multiline`, and XAML, Compose and Flutter honoured it, so the note-type editor's card templates were one line here and a text area there.
  - The value, name, placeholder, `disabled`, `read-only`, `auto-focus` and `onChange` wiring is shared with the single-line field; a `<textarea>` just takes no `type`.
  - Enter is a line break in a text area, so a multiline field gets no Enter-to-`onCommit` branch; Escape still raises `onCancel` (UI29 §2.1).

## 2026-09-25 (checkbox row index)

- **`HostCheckbox` in a list reports which row changed (UI29-2 §2.1.1).** Inside a `For`, an `onToggle` that targets `( index : number )` now carries the row index, exactly as a `HostButton` click does. Before, it carried only the new checked value, so a list of checkboxes could not say which item was toggled, and `mosaic-pkg-checklist` had to draw a toggle button beside a "☐" glyph. Any other single parameter still receives the checked value.
  - The index form dispatches through `HostButton`'s event builder (`onChange={() => dispatch({ type, index: i })}`). `checked` accepts a loop binding or row expression, read with `Boolean(...)`; `label` takes the same forms as a `HostButton` label.

## 2026-09-23

- The legacy `Input` path (including its `<textarea>` form for `multiline: true`) now carries the authored `a11y-label` as `aria-label`. It used to drop the name while `HostInput` kept it. Both paths share `push_text_field_aria_label` (J3b-pre, #14416).

## 2026-09-20

- Prevent programmatic selection reveal and intermediate row-window geometry from feeding back into native table scrolling (#15753).

## 2026-09-12

- HostInput inherits parent font family and size by default; authored styles and valid numeric typography bindings retain precedence.

All notable changes to this package will be documented in this file.

## [Unreleased]

### Added -- `HostNavigationSplit` semantic web lowering (UI29-6, #15666)

`HostNavigationSplit` now emits a flex shell with a named `<nav>` pane and a
`<section>` detail region. `pane-width` becomes the pane's flex basis; runtime
collapse remains UI48 work rather than a hand-rolled resize event.

### Added -- `HostButton` `selected` lowers to `aria-pressed` (UI86, #15420)

`selected : …` on a `HostButton` now emits `aria-pressed`. This is how a
component such as `SegmentedControl`, `Tabs` or `ListGroup` tells a screen
reader which option is current, without writing the word "selected" into the
option's name.

| authored | emitted |
| --- | --- |
| absent | nothing (an ordinary push button) |
| `true` / `false` | `aria-pressed={true}` / `{false}` |
| slot, loop binding or expression | `aria-pressed={Boolean(…)}` |

Why these choices:
- **`Boolean(…)`:** only a boolean can be rendered. A string or number would
  otherwise be written through as-is.
- **`false` is still emitted:** that is what marks the button as one of a
  set (UI86 §3.2).
- **Invalid values are refused, not dropped.** A string or number literal, or
  an empty expression, returns the new `PipelineEmitError::InvalidPropValue`.
  An unsafe binding name returns `UnsafeSlotName`.

### Fixed -- list story fixtures render as TypeScript arrays (#15428)

`ts_literal_for_fixture` turns a list fixture into a typed array literal in
`main.tsx`'s fallback props, e.g. `[["Board", "Board, selected"]]`, with
every string escaped. A shape that does not match the slot keeps the
generated `[]`, so the project still type-checks.


### Fixed -- a comma inside a style value could inject JavaScript into a generated `fill={...}` (#15221)

`path_paint_jsx` recovers `background`, `borderColor` and `borderWidth` from
an already-serialized React style-object body and writes each into an
**unquoted JSX expression container**. The recovery split that body on every
comma and colon, which is wrong the moment a value contains one -- and values
do: font stacks are comma-separated, and `rgba(r,g,b,a)` is the shape of the
default `$color-border` token.

So a fragment from inside somebody else's quoted value was read as the
property being looked up:

```
  fontFamily: "x, background: (globalThis.pwn=1), y"
    -> fill={(globalThis.pwn=1)}
```

That is arbitrary JavaScript in an expression position, reached from an
ordinary authored stylesheet rather than anything hostile. The same split
also truncated `background: "rgba(255,255,255,0.12)"` to `fill={"rgba(255}`,
an unterminated literal that stops the generated component compiling.

**The body is not a flat declaration list**, which the first version of this
fix missed. `build_part_style_map` splices every state block in as a nested
object inside a spread -- `...((cond) ? { a: 1, b: 2 } : {})` -- so a scanner
that knows about string literals but not bracket nesting treats the comma
inside `{ .. }` as a separator. It then mines a CONDITIONAL block for
declarations, painting a state-only value unconditionally and dragging the
block's closing scaffolding into the JSX expression, which closes it early:

```
  strokeWidth={9 } : {})}
```

Reached by ordinary authored mosstyle -- any `Path` part with a
multi-property state block. Bracket depth is tracked now.

The scan honours string literals and backslash escapes, and splits a
declaration at its first top-level colon so a value containing one (a URL)
keeps it. Every value the emitter writes into that body is a well-formed JS
literal or expression by construction, so a correct parse cannot recover
anything invalid in the position it lands in -- which is why the fix is the
parse rather than a validator at the sink, where a legitimate
state-conditional ternary would have been rejected.

**Reachable, not currently triggered.** `mosaic-pkg-spice-workbench` is the
one package using `Path`, and it emits six real SVG shapes -- but no
stylesheet authors a comma-bearing value today, so emitted output for it and
for task-app, visicalc and engram-app is byte-identical.

### Fixed — a table row kept none of its style (#15051)

`<tr>` was emitted bare. A `Row` inside `HostTableBody` was the one element in
this emitter that consulted no style at all, so both an authored part style and
a bound dimension were dropped.

```
before   <tr>
after    <tr style={{ height: rowHeight }}>
```

**The issue's premise was half wrong, and measuring said so.** It reported that
the `height: slot: row-height` binding was lost while "static part height still
applied". Driving the emitter directly, a static `height: 42px` on the same row
was dropped too — the `<tr>` carried no style attribute of any kind. Both halves
are fixed and both are asserted.

The general walker's full treatment is deliberately **not** reproduced on the
row: a `<tr>` has no built-in flex style to merge, and `state-when-*` on a table
row is unused and untested here. Static part style plus bound dimensions is what
the issue is about and what the tests exercise; a state spread on a table row
would still be dropped, and that is stated rather than silently half-done.

The test includes the control — a row with neither a part nor a binding keeps
the bare `<tr>` — so it cannot pass by attaching an empty style object to every
row.

### Changed — `HostScroll` honours its axis, and no longer scrolls both ways (UI61, #14854)

Same deliberate narrowing as the html backend: the bare `overflow: "auto"`
became `overflowY`/`overflowX`, with `axis: both` retaining the shorthand.

`authored_overflow_uses_a_type_safe_override` keeps its subject — an authored
`overflow` follows the built-in fragment and so wins the spread merge — and
only the built-in fragment it quotes has moved.

### Added — `HostInput.disabled` (#14786)

`HostInput` had `read-only` but no way to say *unavailable*, so a control the
toolkit styled as disabled stayed fully interactive. `disabled` now binds as
its own JSX attribute, separate from `readOnly`: a disabled input is skipped by
focus and announced as unavailable, a read-only one is not.

Spec: `code/specs/UI58-hostinput-disabled.md` (#14786). Landed on all eight
backends in one change — a partly-landed prop would make a disabled input
*less* restricted on whichever backend lagged.

- Bind numeric font sizes on Text, HostButton, HostInput and HostTable after
  authored styles. Invalid live values preserve the fallback; invalid literal
  shapes and unsupported placements fail compilation.

- Preserve Text accessibility in the compiler pipeline: level-two headings,
  literal/slot accessible names, and hidden/decorative text. Heading defaults
  retain authored typography without browser-added margins.

### Added - native browser HostSlider

- Lower `HostSlider` to a controlled native range input with slot-backed
  value/bounds, disabled and accessibility bindings, continuous numeric
  changes, and pointer/key/blur numeric commit dispatches.

- Support authored table focus and accessible names. Preserve focus in nested
  controls and return to the table when Enter/Escape removes a cell editor.

- Give opted-in row windows a full-table physical scroll extent using measured,
  React-owned spacers. Preserve native scroll position and bounded realization;
  exclude spacer rows from capacity and selected-cell coordinates.

- Route opt-in table wheel input through measured signed row shifts, retaining
  fractional motion across renders and releasing horizontal/zoom/boundary input.

- Lower authored table-cell roles to semantic row/column headers or data cells,
  putting authored geometry on the actual wrapper. Preserve unannotated cells.
- Reveal logical data columns past pinned row headers in either layout direction.

### Added - measured table capacity

- Opt-in HostTable onViewportRows observes its scroll frame and measured rows,
  subtracts sticky sections, and dispatches changed uniform row capacity.
- Coalesce observations, retain deduplication across renders, and disconnect and
  cancel queued callbacks on ref cleanup for React 18 and React 19.
- Diagnose unavailable observation, missing scroll frames and nonuniform rows.

### Fixed - authored overrides of primitive defaults

- Merge nonempty style fragments with an object spread so repeated or overridden
  default properties retain author precedence without TypeScript TS1117 errors.

### Added - table selection reveal

- Tables with bound selected-row/selected-col slots reveal the rendered body
  cell within the nearest scroll frame, accounting for sticky header height.
  Invalid or absent coordinates do nothing; focus is not moved.

### Fixed - authored table section styles

- Preserve named part styles on HostTableHead, HostTableBody and HostTableFoot,
  including empty sections. This enables composed sticky headers in HostScroll.

### Added - UI49 slot-owned style-state activation

The pipeline emitter now lowers model-owned mosstyle states to conditional
inline-style spreads driven by their owning `one-of` slot. The shared part
style entry carries those spreads into generic nodes and specialized host
primitives alike, orders simultaneous axes by `.mil` slot declaration order,
and keeps existing built-in-state and UI36 bound-style precedence intact
(#14305).

### Fixed - emitted projects are relocatable

`vite.config.ts` now sets `base: "./"`. Vite defaults to `"/"`, so an emitted
project built for production referenced `/assets/index-HASH.js` — resolvable
only when the app is served from the root of a domain. Served from a
subdirectory (a GitHub Pages project site, a staging path, an unzipped bundle
served one level up), `index.html` returns 200 and its script 404s, so the page
renders blank. That reads as a working deploy with no content rather than as a
failure, which is why it survived.

Engram's v0.3.0 web release shipped with this defect and is what surfaced it.
Engram is the first app to build through `--emit-project`, so it is the first
to depend on this generated config at all: `task-app` hand-maintains its own
Vite shell and set `base: "./"` there from the start, with a comment naming the
exact failure. The emitter's default had therefore never been exercised by a
shipping app, and was wrong the whole time. Fixed at the emitter, where it stops
being every app's problem.

### Fixed - preserve HostInput accessible names (#13717)

The pipeline emitter now lowers literal, slot-backed, and expression-backed
`HostInput.a11y-label` values to the input's native `aria-label` attribute.

### Fixed - preserve HostButton accessible names in pipeline output (#13691)

The React pipeline emitter now lowers literal, slot-bound, and expression-bound
`HostButton.a11y-label` values to `aria-label`, allowing compact glyph controls
to retain a descriptive name inside repeated rows.

### Fixed - keep native `elevation` intent out of React CSS (#13518)

React emission now omits Mosaic's platform-neutral `elevation` token while
preserving the authored `box-shadow` that renders the same intent on the web.
Generated TaskApp themes therefore satisfy React's `CSSProperties` type instead
of leaking `elevation: "raised"` into every raised surface. A focused emitter
test locks both halves of the contract.

### Security - validate HostLink.href's URI scheme, literal and slot-bound (#13052)

Follow-up to #12038 (the identical XAML gap). Both a literal `href="..."`
and a slot-bound `href={u}` were spliced into a real `<a>` with no scheme
check — React does not itself sanitize `javascript:`/`data:` URLs in a
plain `href` attribute (a known React footgun), so this was a real XSS
vector reachable from a third-party layout (layout/style source is a trust
boundary).

Added `has_disallowed_uri_scheme` (new `PipelineEmitError::UnsafeUriScheme`
variant) rejecting a literal disallowed-scheme href at compile time. A
slot-bound href is validated at runtime instead: a new module-level
`isSafeUri(raw)` helper is emitted once (gated on
`layout_contains_slot_bound_host_link_href`, matching the existing
hook-import gating pattern) and every slot-bound `href={x}` becomes
`href={isSafeUri(x) ? x : "#"}`. A relative reference with no scheme at
all (`"#"`, `"/about"`) is unaffected in both paths — the common
in-app-routing shape.

Two rounds of security review caught two real gaps in the scheme
detection, both fixed here: a leading space or embedded tab/CR/LF (e.g.
`" javascript:alert(1)"`) made the first-character-alphabetic check fail
and misclassified the string as "no scheme, therefore safe" — but a
browser strips that whitespace before parsing the scheme, so it's really
`javascript:`. The first fix trimmed leading/trailing whitespace, but a
second review round found that JS `\s` only covers whitespace-class
characters, not the full C0-control range a browser actually strips
(e.g. `\x01`, `\x1B` bypassed it) — the `isSafeUri` helper's normalization
now strips the full C0-control-or-space range (codepoints 0x00-0x20) at
each end, matching the Rust-side check exactly. Verified by extracting the
real generated helper text via a Rust test and executing it under Node.js
against both bypass classes, not just asserted.

### Added - UI36: `background` joins the bindable-property list

UI36's `dynamic_size_style` hard-listed exactly six literal size properties
(`width`/`height`/`min-width`/`max-width`/`min-height`/`max-height`).
`background` didn't fit that list by name, but it fits UI36's own stated
purpose exactly — "a value a stylesheet cannot know" — for a continuously-
filling progress ring's `conic-gradient(...)`, computed by the host the same
way a Gantt bar's width already is. Renamed `dynamic_size_style` →
`dynamic_bound_style` and `SIZE_PROPS` → `BINDABLE_PROPS` (four call sites)
since "size" no longer described every entry; the mechanism itself (three
value shapes, same bound-value-beats-static-style precedence) is unchanged.
Purely additive to existing size-prop usage.

Found building task-app's icon assets (`task-app-icon-assets-v1.md`) — the
progress ring was the one shape in that slice that couldn't be built from
already-existing capability.

New tests (`ui36_background_can_come_from_an_expression`,
`ui36_bound_background_overrides_the_part_style`) alongside the existing
UI36 property tests.

### Added - HostTooltip: expression-bound `text` (UI29-4 extension)

`HostTooltip`'s `text` prop previously accepted only a string literal or a
`slot:` reference — no way to say "a different tooltip per row" inside a
`For` loop, since a slot is one scalar value for the whole component, not
per-iteration. `text: ( t[7] )` now lowers to `title={t[7]}`, the raw
expression emitted verbatim (`find_expr_prop`, mirroring `find_string_prop`/
`find_slot_ref_prop`) — the same "expression text is verbatim" discipline
UI36 already established for size props. Purely additive: existing
literal/slot usage is unaffected, checked first, same as before.

Found building task-app's richer Gantt (`task-app-richer-gantt-v1.md`) —
per-bar hover tooltips needed content that varies per `For`-loop row, which
had no expressible form before this.

### Added - UI37: generic-container payload dispatch

`build_emit_handlers` (the generic connects-wiring path used by `Box`/`Row`/`Column`/
`Stack` — everything that isn't a "dedicated" primitive like `HostButton`/`HostInput`/
`HostLink`) previously always dispatched a void action, regardless of what the target
emit declared. A payload-carrying target emit's declared params now resolve from
**named props on the same node** — literal / slot-ref / expression, resolved via
`drag_value_expr` (UI35's `drag-key` resolver; not drag-specific despite the name,
this is its second caller). A declared param with no matching prop is a hard compile
error, not a silent `undefined` — the same "accepted-but-ignored is the worst outcome"
principle UI36 established for size props.

This is what lets `mosaic-pkg-grid`'s `Cell` (a `Box`) actually deliver `Grid`'s
`onNavigate(row, col)` — declared since that package's v0.1.0, never deliverable by
any consumer until now. See `code/specs/UI37-generic-payload-dispatch.md`.

### Fixed - a payload-carrying `HostInput` `onCommit` now actually carries the payload

`onCommit`'s merged `onKeyDown` handler always dispatched `{ type: "..." }` with no
payload, regardless of what the target emit declared — a payload-less dispatch against
a payload-carrying emit type (e.g. `mosaic-pkg-grid`'s `Cell`/`Grid`, which declare
`onEditCommit(value: text)`) meant the generated component **failed to typecheck**.
Found building the task-app sheet view — the first `HostInput` `onCommit` consumer in
the repo with a declared payload.

Now: if the target emit's declared params are non-empty, the Enter branch dispatches
`{ type: "...", value: e.currentTarget.value }` (`currentTarget`, not `target` —
`KeyboardEvent<T>.target` is the loose `EventTarget`, unlike `ChangeEvent<T>.target`,
which the existing `onChange` handler already relies on being narrowed). A void
`onCommit` (no declared params) stays exactly as before — adding an unrequested `value`
field there would trip TypeScript's excess-property check on the object literal
instead of fixing anything.

### Changed - drag keys may come from an expression

`drag-key` / `drop-key` / `drag-kind` / `drag-label` now accept an **expression**, not
just a string literal or a slot ref. This is how a key arrives from a loop binding —
`drop-key: ( col[1] )` per column, `drag-key: ( card[2] )` per card — which is to say:
it is what a kanban board needs.

The original code rejected anything that wasn't a literal or a slot, on the reasoning
that an unhandled shape should fail loudly rather than degrade to an empty key. That
half was right and is kept (an emit ref is still an error). Refusing the *expression*
was not: it made the drag family unusable from inside a `For`, i.e. unusable for the
one layout it was designed for. Found by building that board.

### Fixed - hook imports are narrowed to what a component uses

`useEffect` was imported whenever any hook was needed, including for a component whose
only hook consumer is the drag controller — which uses none. That trips
`noUnusedLocals` (TS6133) and breaks `tsc -b` under a strict host tsconfig, the same
trap already documented for unread slots. Now: `useRef` always, `useEffect` only for
dialogs and indeterminate checkboxes, `useState`/`useId` only for drag.


### Added - host-owned surface composition

`HostSurface ( content: slot: ... )` now mounts the supplied `ReactNode` in a
shared MSL-styled container, enabling the same Venture browser package in both
React and Electron shells.

### Fixed - two styles that were silently discarded

Both were found while polishing the task-app UI, and both had the same shape: the
emitter accepted the author's input and then produced nothing, with no diagnostic.

- **`align: center-vertical` emitted `align: "center-vertical"`** — which is not a CSS
  property, so browsers dropped it. **Nothing using it was ever actually centred.** It
  is now translated to `alignItems: "center"` (with `center-horizontal`, `center`,
  `start`, `end`, `space-between` mapped alongside). An unrecognised value still falls
  through to the escaped generic path rather than being dropped.
- **`Text ( content : "literal" )` rendered `<span></span>`** — a literal `content:`
  returned `None`, and the doc comment claimed the "standard Text walker" handled it
  instead. There was no such path. It is now emitted as a JS string expression, so the
  text appears *and* is escaped. This went unnoticed because no `.mll` in the repo used
  a literal `content:` until the task-app rail needed a static wordmark and a section
  heading — both of which came out blank.

4 new tests (196 total).

**Worth knowing:** nothing in the pipeline validates mosstyle property names, which is
exactly how `align` survived. A sweep of all 109 `.msl` files (4 026 declarations, 44
distinct property names) found `align` to be the *only* non-CSS name in the repo, so
there is no second instance today — but a typo in any `.msl` still becomes a dead
declaration with no warning. A validation pass in `mosaic-analyzer` is the durable fix
for the class and is not attempted here.


### Added - UI36 data-driven sizing (`width` / `height` from a slot or expression)

The size props `width`, `height`, `min-width`, `max-width`, `min-height` and
`max-height` now accept a **slot binding or an expression**, not just a literal number,
and lower into the emitted component's style object. See
`code/specs/UI36-data-driven-sizing.md`.

This closes a hole in the layout/style split. mosstyle deliberately bakes its values at
compile time, which is right for almost everything — but some sizes are only knowable
at run time: the length of a Gantt bar, a progress fill, a proportional column. No
authored CSS can say *"as wide as this row's data"*.

Worse, the obvious attempt **failed silently**: `width: slot: bar-width` parsed fine and
was then discarded, because the only reader was `find_number_prop`, which matches a
literal number and nothing else. An author had no way to distinguish a working binding
from an ignored one. A binding the grammar accepts must now either take effect or be
reported — never be dropped on the floor.

| author writes | emitted |
|---|---|
| `width: 120` | `width: 120` (CSS px) |
| `width: "50%"` | `width: "50%"` |
| `width: auto` | `width: "auto"` |
| `width: slot: bar-width` | `width: barWidth` |
| `width: ( row[2] )` | `width: row[2]` |

- **A bound size is emitted last** — after the base part style *and* after any state
  spreads — because data outranks decoration. Otherwise a `state hover { width: … }`
  would silently clobber the host's value, reintroducing the original complaint in a
  subtler form.
- **Additive only:** a layout that binds no size emits byte-identical output, pinned by
  a test, so no existing Mosaic app is affected.
- Escaping is unchanged per shape: a slot goes through `validate_slot_or_field_name`, a
  string and a keyword through `js_string_literal`, and an expression is verbatim — the
  same trust model already applied to `content:`, `label:`, `If`, and `For`.
- Rejected loudly: a non-size value (an emit ref), and a non-finite numeric literal that
  would otherwise emit a bare `inf` identifier.
- 11 new tests (192 total).

## [Unreleased]

### Added - UI35 drag-and-drop lowering (`HostDraggable` / `HostDropTarget`)

The React backend now lowers the kernel's two new drag primitives (see
`code/specs/UI35-host-drag-drop.md`). Before this, a kanban board — "drag a card
to another column" — was simply not expressible in Mosaic; every app had to drop
to hand-written host code.

The lowering deliberately does **not** use the HTML5 drag-and-drop API. Three
contracts from the spec drive the design:

- **Touch works.** HTML5 `dragstart`/`dragover` never fire on touch devices, so
  the emitted code uses **pointer events** (`onPointerDown` / `onPointerEnter` /
  `onPointerUp`), which are unified across mouse, pen, and touch.
- **Keyboard is equivalent, not an afterthought.** Every draggable is
  `tabIndex={0}` with `role="button"` and `aria-roledescription="draggable"`.
  Space/Enter grabs, arrows move the cursor across `[data-mosaic-drop-key]`
  targets, Space/Enter drops, Escape cancels — and a keyboard drop dispatches
  the *same* event as a pointer drop, so the app cannot accidentally support one
  and not the other.
- **Screen readers are told what happened.** A visually-hidden
  `aria-live="polite"` region is emitted alongside the tree and updated on grab,
  move, drop, and cancel.

Implementation notes, following the `HostDialog` precedent:

- `layout_contains_drag` is a presence check, not a node table — the drag
  controller is *shared* by every draggable in a component, so one flag is all
  the emitter needs. It gates the `useState`/`useRef` imports and the controller
  block, so a layout with no drag emits byte-identical output to before (pinned
  by a test).
- `emit_drag_controller_hooks` emits the one controller: the grabbed payload
  (`useRef`), the hovered target (`useState`), the live region (`useRef`), and
  the `mosaicPosition` helper that turns a pointer's Y within the target's bounds
  into `before` / `after` / `into` by thirds.
- **Drops are proposals, not mutations.** The emitted handler dispatches
  `{ key, kind, targetKey, position }` and does nothing else; the engine decides
  whether the move is legal. The emitter never reorders anything itself.
- **Keyboard equivalence is structural, not duplicated.** A keyboard drop does
  not re-implement the pointer drop — it dispatches a real `pointerup` at the
  hovered target so the target's own handler runs. There is exactly one drop
  path, so the two can never drift into dispatching different payloads. A
  release with no target under the cursor degrades to a cancel rather than
  leaving the drag stuck in flight.
- **Target lookup is scoped to the component instance** with `useId`: drop targets
  are stamped with the instance id and lookup filters on it. A document-wide query
  would let arrow keys in one mounted board walk onto — and announce — a drop
  target belonging to a different one. Scoping deliberately does *not* wrap the
  tree in an element: a wrapper is invalid inside `<tbody>`/`<ul>`/`<select>`
  (the parser hoists non-table content out of a table), and this emitter lowers
  components into exactly those contexts. It also would not have worked — a
  *child* component'''s targets sit inside the wrapper'''s subtree too.
- **`onDragEnd { dropped }` reports the real outcome.** A keyboard release returns
  whether the target actually accepted, not merely that an event was dispatched:
  a disabled target bails out of its own handler, and reporting success there
  would leave the drag stuck in flight (so the next Space releases instead of
  grabbing) while claiming the card had landed. Disabled targets also drop their
  key attribute entirely, so the keyboard cursor cannot land on a target the
  pointer could never hover.
- **The hovered target lives in a ref**, mirrored into state only to drive
  re-render. Keyboard auto-repeat fires far faster than React commits, so reading
  the state value would recompute the same next position repeatedly and the
  cursor would stall while an arrow key is held.
- **The keyboard drop survives jsdom.** `PointerEvent` has no constructor there,
  so the emitted code feature-tests and falls back to `MouseEvent` — otherwise the
  standard React test environment would throw on the very path that proves the
  keyboard contract.
- An unhandled shape on `drag-key`/`drop-key` is now an **error**, not a silent
  degradation to an empty key (which would still register and match other keyless
  targets — cards landing in the wrong column rather than a build failure).
- **Generated names live in a `mosaic$…` namespace.** Slot identifiers are
  camel-cased from kebab-case and validated against `^[_A-Za-z][_A-Za-z0-9]*$`,
  so they can never contain `$`. A slot innocently named `mosaic-drag` therefore
  cannot collide with the controller — without the namespace it would emit a
  parameter and a `const` of the same name and fail to compile.
- Controller helpers are emitted **per half used**: a drop-target-only component
  does not get the grab/cancel/step helpers, and vice versa, because an unused
  local trips `noUnusedLocals` (TS6133) under a strict host tsconfig.

12 new tests cover each contract, the scoping, the namespace collision, and the
absence case (a layout with no drag emits byte-identical output to before).

### Fixed - destructure only the props the component body references

The generated component previously destructured *every* slot in its parameter
list, even slots the layout never reads (e.g. Grid's forward-compat
`totalHeight`). Under a strict host `tsconfig` (`noUnusedLocals` /
`noUnusedParameters`) that tripped `TS6133: 'x' is declared but its value is
never read`, breaking `tsc -b` — as it did for the visicalc React demo's
`npm run build`. `emit_function` now builds the body first and destructures only
the slots whose camelCased identifier actually appears in it (via
`body_references_identifier`, a whole-identifier match, not a substring). Unread
slots stay in the `{Component}Props` interface — so callers may still pass them —
they're just no longer bound as unused locals. `dispatch` remains destructured
last unconditionally (UI24 §3.3, the required event-sink contract). Verified: the
visicalc React demo's `npm run build` (tsc + vite) now passes.

### Changed - `--emit-project` Vite shell uses a host adapter

`src/main.tsx` now mounts the generated component through
`window.mosaicHost.getProps` and `window.mosaicHost.handleEvent`, with
deterministic sample values as fallback props. Previously the Vite shell only
passed sample props and logged events locally, which made generated app shells
hard to wire to shared business logic.

The generated shell also listens for a `mosaic-host-ready` browser event and
refreshes props when it fires, allowing async WASM or Electron host installers
to attach `window.mosaicHost` after the React bundle has loaded.

The React project shell now also emits `tsconfig.json`, matching its
`npm run build` script (`tsc && vite build`) so generated shells are directly
type-checkable.

### Added — UI28-1 §6.3 — Automatic React keys for `For` iterations

Every `For` body is now wrapped in a `<React.Fragment key={...}>` so
React's reconciler always has a stable per-iteration identity. This
is the UI28-1 §5 performance property the spec promises — eliminates
React's "Each child in a list should have a unique 'key' prop"
runtime warning by default.

Two emission shapes:

- **Author bound `index: <name>`** — that name doubles as the
  React.Fragment key source. Callback signature is `(<as>, <index>)`,
  wrapper is `<React.Fragment key={<index>}>`.
- **Author omitted `index:`** — emitter injects an implicit `_idx`
  parameter into the .map callback and uses it as the key. Callback
  signature is `(<as>, _idx)`, wrapper is `<React.Fragment key={_idx}>`.
  The underscored name signals "framework-internal"; author body code
  is unaffected.

The wrapper is always the long-form `<React.Fragment>`, never the
shorthand `<>`, because JSX shorthand fragments cannot carry
attributes. Multi-child bodies that previously wrapped in `<>...</>`
now wrap in `<React.Fragment key={...}>...</React.Fragment>` —
single-child bodies, which previously emitted bare, also gain the
keyed wrapper for uniformity.

A new layout-scan helper `layout_contains_for` extends the file-
header import detection: any component whose layout has a For now
triggers `import React from "react";` (otherwise the file would
reference the `React` namespace without importing it). Components
without For or React.*-typed slots still skip the import — the
existing `noUnusedLocals` discipline holds.

5 new tests + 4 snapshot tests updated to assert the new shapes.
Total tests: 198 (was 193, +5). Notable:
`ui28_1_react_for_with_explicit_index_uses_that_name_as_key`,
`ui28_1_react_for_without_index_injects_implicit_idx_for_key`,
`ui28_1_react_for_kebab_case_index_camel_cases_in_both_callback_and_key`,
`ui28_1_react_for_triggers_react_namespace_import_even_for_primitive_only_interface`,
`ui28_1_react_for_multi_child_body_still_uses_react_fragment_wrapper`.

### Added — UI32-K-react — `--emit-project` Vite shell

Mirrors the XAML pattern (UI32 spec §2.1, PR #3917, spec PR #4286)
for the React backend: when `EmitOptions::emit_project` is on, the
emitter returns a `ProjectFiles` value alongside the component TSX
so `mosaic-compile --backend react --emit-project` produces a
runnable Vite project. Author types `npm install && npm run dev`
and sees the component at `http://localhost:5173` — no host code
required.

New public API:

- `pub struct EmitOptions` — `emit_project: bool`, pinned versions
  (`pinned_react`, `pinned_vite`, `pinned_vite_react_plugin`,
  `pinned_typescript`, `pinned_types_react[_dom]`,
  `pinned_node_engines`), optional `package_name` override.
- `pub struct ProjectFiles` — `package_json`, `vite_config`,
  `index_html`, `main_tsx`, `readme` (UI32 spec §2.2 React row).
- `pub enum ProjectShellError` — `InvalidNpmPackageName(String)`
  surfaced through `PipelineEmitError::UnsafeSlotName`.
- `pub struct PipelineEmitResultWithProject` — `output`,
  `component_name`, `project: Option<ProjectFiles>`.
- `pub fn from_pipeline_with_options(...)` — new entry point.
  Existing `from_pipeline(...)` is unchanged (3-arg signature).

Emitted shell:

- `package.json` — pinned react@18.3.1, react-dom@18.3.1,
  vite@5.4.10, @vitejs/plugin-react-swc@3.7.1, typescript@5.7.2,
  @types/react@18.3.18, @types/react-dom@18.3.5. `engines.node`
  floors at `>=18.0.0`. All deps exact-pinned (no `^`/`~`/`*`/
  `latest`/`>=`) per UI32 spec §3.6.3.
- `vite.config.ts` — Vite 5 + React-SWC plugin.
- `index.html` — Vite root with `<div id="root">` +
  `<script type="module" src="/src/main.tsx">`.
- `src/main.tsx` — `createRoot(...).render(<StrictMode>
  <Component dispatch={(ev)=>console.log("event:",ev)} />
  </StrictMode>)`. Imports sibling-relative (`../{Component}`)
  so the `.tsx` stays at project root.
- `README.md` — prereqs (Node ≥18), run commands, file map.

Banner on every file (spec §3.5): `// AUTO-GENERATED by
mosaic-compile --emit-project. Edits will be overwritten on next
emit. // Fork the file (remove this banner) to customise.`
package.json uses a `"//"` key for the banner (JSON has no
comments).

Validation per spec §3.6.2: derived npm name flows through
`is_valid_npm_name` which enforces lowercase + ≤214 chars +
no leading dot/underscore + URL-safe chars. Auto-derivation
(`mosaic-{kebab(Component)}`) produces a valid name for any
PascalCase component. An explicit `package_name` override that
fails the check returns `ProjectShellError::InvalidNpmPackageName`
fail-loud — no silent substitution.

10 new tests pin: back-compat (default = no shell, identical
TSX), emit-true returns shell, banner on every file, byte-
determinism, invalid name rejected, name derivation, exact pinning
+ no forbidden version forms (engines.node correctly exempted),
file enumeration tripwire, no env reads, is_valid_npm_name truth
table. Total React emitter tests: 193 (was 183, +10).

**Scope note: lockfile vendoring deferred to L2.1 follow-up.**
UI32 spec §3.6.3 mandates a vendored lockfile (`package-lock.json`)
alongside the pinned `package.json`. Generating one without
shelling to `npm install` at emit time (which would violate spec
§3.8) requires a separate offline-lockfile script that's out of
scope for the L2 cycle. Workaround for now: pin exact versions
in `package.json` (no `^`/`~`); `npm install` will fetch the
exact top-level versions but transitive deps remain unpinned.
Tracked as L2.1.

### Added — UI31-L10 — For-in-HostTable section + Keyword content seam

Three coordinated extensions that let `HostTable` compositions drive
dynamic row data through For loops while keeping semantic
`<table>`/`<thead>`/`<tbody>`/`<tr>`/`<th>`/`<td>` markup:

- **For-of-Row in a section** — `HostTableBody { For (each:…, as: row)
  { Row { … } } }` now lowers to
  `<tbody>{rows.map((row) => <tr>…</tr>)}</tbody>`. Without this
  seam the generic walker would have produced
  `<tbody>{rows.map((row) => <div>…</div>)}</tbody>` — `<div>`
  inside `<tbody>` is HTML-parser-invalid and breaks every
  backend's table semantics.

- **For-of-cell in a Row** — `Row { For (each:…, as: header) { Text
  (content: header) } }` now lowers to
  `<tr>{cols.map((header) => <th><span>{header}</span></th>)}</tr>`.
  The seam produces one `<th>`/`<td>` per item rather than wrapping
  the entire `.map(...)` in a single cell.

- **Keyword content in Text** — `Text (content: <For-binding>)` now
  interpolates as `<span>{binding}</span>`. Previously the Text
  emitter only handled SlotRef content; Keyword content fell
  through to the generic emit (empty `<span></span>`), so cells
  iterated by a For rendered blank. Slot names pass through
  `is_safe_js_identifier` so an unsafe keyword like `"x; alert(1)"`
  drops silently rather than landing in the JSX interpolation.

Together these enable the L10 VisiCalc Grid migration: the demo's
`Grid.desktop.mll` + `Grid.touch.mll` now compose from HostTable*
kernel primitives instead of the legacy built-in `Grid` primitive,
producing semantic table markup on every backend that has the UI31
HostTable lowering (React + HTML get this PR's For seams; the
WebComponent + Flutter + Qt + SwiftUI + XAML backends still produce
broken For-in-section output and are tracked as follow-ups).

4 new tests, total 183 (was 179):
- `host_table_for_of_row_in_body_emits_map_of_tr`
- `host_table_for_of_cell_in_head_row_emits_map_of_th`
- `text_with_keyword_content_lowers_to_span_with_binding_expr`
- `text_with_unsafe_keyword_content_drops_silently`

### Added — UI29-4 `HostLink` + `HostTooltip` + `HostNumberInput` (U29-4-K-react)

Three new kernel primitives lower to React widgets:

- **`HostLink` → `<a href onClick>`**
  - `href: str|slot` → `href="..."` / `href={slot}`
  - `label: str|slot` → JSX text body
  - `target: new-tab` → `target="_blank" rel="noopener noreferrer"`
    (security default — prevents reverse-tabnabbing per the
    HTML5 living-standard recommendation and the eslint-plugin-
    react `react/jsx-no-target-blank` rule)
  - `target: parent | top | same` → standard HTML `target=` values
  - `external: false` keyword → onClick handler with
    `e.preventDefault()` so the host's router takes over
  - `onActivate: emit: onX` → dispatched as `{type:"x", href: ...}`
    (combined with preventDefault when both are present)
- **`HostTooltip` → `<span title={text}>{children}</span>`**
  - `text: str|slot` → `title="..."` / `title={slot}`
  - Single child (or all children) wraps inside the span
  - Plain-text only in v1 per UI29-4 §3.2; rich-content tooltips
    are reserved for UI29-5
- **`HostNumberInput` → `<input type="number" inputMode="numeric">`**
  - `value: slot` → controlled-input `value={slot}`
  - `min` / `max` / `step` numeric literals → matching JSX
    expression attributes
  - `placeholder: str` → `placeholder="..."`
  - `disabled: slot|bool`
  - `onChange: emit: onX` → `dispatch({type:"x", value:
    e.target.valueAsNumber})` — the DOM's standard numeric parser,
    matching the kernel-canonical `value: number` payload
  - `inputMode="numeric"` is always set — triggers the mobile
    numeric keyboard, one of the "what composition loses" items
    flagged in the UI29-4 survey

8 new tests pin: HostLink href+label rendering, the
target="_blank" security pin (rel="noopener noreferrer" pair),
external: false + onActivate combined preventDefault+dispatch,
HostTooltip string + slot text variants wrapping children,
HostNumberInput bare shape (with inputMode), min/max/step
literals, and the onChange valueAsNumber dispatch.

Security review caught no findings. The `escape_for_jsx_double_
quoted` + `validate_slot_or_field_name` / `validate_emit_name`
helpers (added in earlier PRs) already cover the new
interpolation sites; the `target="_blank"` + `rel="noopener
noreferrer"` pairing is emitted as a single literal block so the
two attrs can't be decoupled by future refactors.

### Added — `HostCheckbox.indeterminate` slot (UI29-2 follow-up)

Closes the deferred work flagged in the previous `Added` block.
React's `<input type="checkbox">` cannot reach the tri-state visual
through HTML attributes — `indeterminate` is a JS DOM property on
`HTMLInputElement`, not an HTML attribute. The fix mirrors
`HostDialog`'s `dialog_nodes` infrastructure: a separate
`indeterminate_checkbox_nodes` collection threads through the JSX
walkers, and `emit_function` now emits one `useRef
<HTMLInputElement>` + `useEffect` pair per indeterminate-tracking
checkbox at the top of the function body. The emitted effect:

```tsx
const checkboxRef_0 = useRef<HTMLInputElement>(null);
useEffect(() => {
  if (checkboxRef_0.current) {
    checkboxRef_0.current.indeterminate = !!isMixed;
  }
}, [isMixed]);
```

and the `<input>` lowering gains `ref={checkboxRef_0}` so React
hands the DOM node to the effect. Multiple indeterminate
checkboxes in the same component get distinct ref names
(`checkboxRef_0`, `checkboxRef_1`, …) assigned in DFS source
order — same pattern as `dialogRef_<n>`.

`HostCheckbox` instances WITHOUT an `indeterminate:` slot stay at
the pre-FU minimal shape (no ref, no effect, no hook import).
Keyword-form `indeterminate: true/false` literals don't emit hooks
either — only the runtime-driven SlotRef case does.

3 new tests pin: the useRef/useEffect emission with correct slot
binding, the negative-case "no hooks when slot absent" guard, and
distinct-ref-names-when-multiple regression.

The React backend now matches the indeterminate coverage already
provided by the Qt / XAML / HTML / WebComponent backends. The
spec-promised follow-up is closed.

### Added — `HostCheckbox` + `HostRadio` kernel primitives (UI29-2, U29-2-K-react)

- New `HostCheckbox` lowering emits a native `<input type="checkbox" />`.
  - `checked: slot: c` → `checked={c}` (controlled-input pattern).
  - `disabled: slot: d` / `disabled: true|false` → `disabled={d|true|false}`.
  - `label: "..."` / `label: slot: l` → wraps the input in a
    `<label><input … /> {label}</label>` element (idiomatic React
    single-row pattern, no id-juggling needed).
  - `onToggle: emit: onX` → `onChange={e => dispatch({ type: "x",
    checked: e.target.checked })}`, matching the kernel-canonical
    `checked: bool` payload (UI29-2 §2.2).
  - The `indeterminate` slot is **deferred to a follow-up PR**: it
    requires a `useRef` + `useEffect` pair (DOM's `indeterminate` is
    JS-API-only, not an HTML attribute), and that plumbing is left out
    of this first cut to keep the diff reviewable. Authors who declare
    `indeterminate:` today get a working two-state checkbox; the third
    state is silently dropped until the follow-up.
- New `HostRadio` lowering emits a native `<input type="radio" />`.
  - `checked: slot: c` → `checked={c}` (controlled-input).
  - `group: "name"` / `group: slot: g` → `name="name"` / `name={g}`,
    which couples radios into a browser-enforced mutex set (DOM radios
    with the same `name` deselect each other automatically).
  - `value: "v"` / `value: slot: v` → `value="v"` / `value={v}`, the
    form-submit value the host receives in `onSelect`'s payload.
  - `disabled` and `label` mirror HostCheckbox exactly.
  - `onSelect: emit: onX` → `onChange={e => dispatch({ type: "x",
    value: e.target.value })}` per UI29-2's `value: text` payload.
- v1 keeps each `HostRadio` standalone with its own `checked` slot —
  the host is responsible for the React-state mutex. The proper
  `RadioGroup` userland component is reserved for UI29-2.1.
- 12 new unit tests cover the bare-input shape, controlled-input
  wiring, `disabled`, `label` wrapping, group/value/checked, and the
  onToggle/onSelect dispatch payloads.

### Added — `HostDialog` kernel primitive (UI29-1, U29-1-K-react)

- New `HostDialog` lowering emits React's native `<dialog>` element with
  a paired `useRef` + `useEffect` block that drives `showModal()`/`show()`/
  `close()` from the `open` slot.
  - `modal: true` (default) → `d.showModal()` (top layer + `::backdrop`).
  - `modal: false` → `d.show()` (non-modal popover, in-flow).
  - `open: slot: x` appears in the `useEffect` dep array as `[x]`.
  - `onOpen: emit: onX` dispatches from inside the open branch of the
    effect, in the same tick that calls `showModal()`/`show()`.
  - `onClose: emit: onX` wires the dialog's `onClose` React handler to
    `dispatch({ type: "x" })`.
  - `dismiss-on-backdrop: false` adds `onCancel={e => e.preventDefault()}`
    so Escape / backdrop click does not close the dialog.
  - `title: slot: t` adds an `<h2>{t}</h2>` first child inside the dialog.
  - Children render normally inside the `<dialog>` element via the
    standard children walk (with the title heading inserted first when
    present).
- When *any* `HostDialog` is present in the layout, the emitter adds an
  `import { useRef, useEffect } from "react";` line at the top of the
  generated TSX file. Components without HostDialog continue to omit
  the hook import so strict-mode `noUnusedLocals` hosts stay clean.
- Multiple HostDialogs in the same component get distinct ref names
  (`dialogRef_0`, `dialogRef_1`, ...) assigned in DFS source order.
- 12 new tests covering: empty dialog ref+effect, `open` slot in dep
  array, `modal: true`/`modal: false`, `onClose`, children rendering,
  `title` heading, `dismiss-on-backdrop: false`, hook imports added,
  hook imports omitted when no dialog, multiple dialogs get unique
  ref names, and `onOpen` dispatch placement.

### Added — `For` / `If` / `Else` meta-primitives (UI29 §3.1, §3.2)

- New pipeline emitters for the three control-flow meta-primitives that
  complete the React kernel surface (U29-K-react).
- `For (each: <slot-or-expr>, as: <name>, index: <name>?) { ... }` lowers
  to a JSX `{coll.map((<as>, <index>?) => <body-jsx>)}` expression.
  - SlotRef `each:` camelCases to an identifier; `Expr` `each:` passes
    through verbatim.
  - When `index:` is omitted the callback declares a single parameter.
  - The body renders through the standard tree emitter, so a
    `Text (content: slot: <as>)` reference inside the body resolves to
    `{<as>}` and naturally closes over the callback parameter.
- `If (when: <slot-or-expr>) { <then> }` lowers to `{cond && (<then>)}`
  when no `Else` sibling follows.
- `If` immediately followed by `Else { <else> }` is paired by a small
  sibling-lookahead helper in the container children loop and lowers to
  `{cond ? (<then>) : (<else>)}`.
- An orphan `Else` (no preceding `If`) emits a `{/* Else with no
  preceding If — ignored */}` JSX comment instead of failing the emit.
- 11 new tests covering: slot-ref `each:`, expression `each:`, `index:`
  bindings, body resolving the `as:` name, `If` short-circuit form,
  `If/Else` ternary form, expression `when:`, orphan `Else` comment,
  nested `For` loops, `For` body containing `If/Else`, and a regression
  pin for the plain Box/Text container path.

### Added — Grid sticky header + scroll container (WA5, UI27 §6/§7.3)

- New compile-time keyword prop `sticky-header: true` on the Grid
  primitive. When set, the emitter:
  1. wraps the entire `<table>` in a `<div style={{ overflow: "auto",
     maxHeight: ... }}>` scroll container;
  2. adds `position: "sticky", top: 0, zIndex: 1` to `<thead>`.
- The scroll container takes its bound from a new optional `total-height`
  prop, which accepts either a literal number (`total-height: 600` →
  `maxHeight: "600px"`) or a slot ref (`total-height: slot: viewport-px`
  → `maxHeight: \`${viewportPx}px\``).
- When `sticky-header: true` is set without `total-height`, the wrapper
  still emits with `overflow: "auto"` only; the caller controls the
  scroll bound via its own parent CSS.
- `total-height` without `sticky-header` is a deliberate no-op — sticky
  is the user-facing feature, total-height is its configuration.
- Backwards-compatible: when `sticky-header` is absent or `false`, the
  emitter produces byte-identical output to pre-WA5 (no wrapper, bare
  `<thead>`).
- 5 new tests: literal total-height wraps in scroll div, slot ref
  total-height uses template literal, sticky without total-height omits
  maxHeight but still stickies, no sticky keyword preserves pre-WA5
  output, total-height without sticky is a no-op.
- End-to-end smoke verified via mosaic-compile.

### Added — Grid row stripes via `data-row:even` / `:odd` (WA4, UI27 §5)

- Authors can now declare alternating row colours by attaching `state
  even { ... }` and / or `state odd { ... }` blocks to the
  `sheet/data-row` sub-part. The emitter resolves them via the existing
  composite-key map (`sheet/data-row:even`, `sheet/data-row:odd`) and
  emits a conditional spread per `<tr>`:
  `<tr key={r} style={{ ...base, ...(r % 2 === 0 ? { evenProps } : {}), ...(r % 2 === 1 ? { oddProps } : {}) }}>`.
- Either state can be declared independently — only the declared spread
  appears in the output. When neither is declared, the static
  `style={{ <data-row defaults> }}` path is preserved exactly
  (backwards-compatible).
- `lookup_state` (formerly hardcoded to look up `cell:{state}`) was
  generalised to `lookup_state_on(subpart, state)` so other sub-parts
  can grow state blocks in the same way (e.g. `header-cell:hover` for
  future column-header hover styling).
- 5 new tests covering: even-only emits one conditional spread,
  even+odd emits two in source order, base data-row props precede
  conditional stripes (UI27 §2 cascade), no states keeps the static
  pre-WA4 output, stripes without base props emit solo conditionals.
- End-to-end smoke: a 3-file grid with `state even / odd` blocks
  compiles to TSX with the expected conditional `<tr>` style. Verified.


### Added — Input `placeholder` from string-literal prop values

- The Input emitter consumes the new `LayoutPropValue::String` variant
  (moslayout STRING token) and writes it through as a JSX
  `placeholder="..."` attribute. The placeholder text is escaped for
  JSX double-quoted attribute syntax (`\` and `"` get backslash-escaped).
- The previous known-limitation note in the emitter doc-comment ("string
  literals as prop values aren't yet supported by the grammar") is
  removed; the limitation is resolved upstream in `moslayout-compiler`.
- Two new tests cover the literal binding and the escape rules.

### Changed — Grid selection / editing colours come from `.msl`

- The Grid primitive's per-cell selection (`r === selRow && c === selCol`)
  and editing (`r === edRow && c === edCol`) highlight spreads now read
  their colours from the author's mosstyle source: `state selected
  { ... }` and `state editing { ... }` under `part sheet/cell` are
  surfaced into the part-style map under composite keys
  (`sheet/cell:selected`, `sheet/cell:editing`) and inlined into the
  spread. When either state block is omitted the emitter falls back to
  the same hardcoded defaults it shipped before (`#264f78` selected,
  `#1f4f3f` editing), so existing demos render unchanged.
- The part-style map now generally exposes one entry per declared state
  block via the composite key `{part}:{state}`. Other emitters that
  want per-state lookups (Input hover, Button pressed, etc.) can read
  the same shape without re-walking the `StyleDef`.
- Three new tests: author selected overrides default, author editing
  overrides default, mixed case where only one state is declared still
  uses the default for the other.
- The VisiCalc demo's `Grid.dark.msl` now declares `state selected` and
  `state editing` blocks under `part sheet/cell`, keeping the rendered
  output identical while moving the colours to the theme.

### Added — Grid `column-widths` slot ref

- The Grid primitive now reads an optional `column-widths` slot-ref prop
  (UI26 §2.1). When bound, the emitter writes a `<colgroup>` between the
  opening `<table>` and the `<thead>`, mapping each width to a
  `<col style={{ width: "${w}px" }} />`. Both `<th>` and `<td>` in the
  same column inherit the width through the standard HTML table model.
- When the prop is absent (existing demos), no `<colgroup>` is emitted,
  preserving the previous flex-default behaviour.
- Two new tests cover both branches.
- The VisiCalc demo (`code/programs/mosaic/visicalc/Grid.mil` and
  `Grid.desktop.mll`) was updated to declare and bind the slot, and
  `App.tsx` now passes `state.columnWidths` through. Resolves known
  limitation #5 in `code/programs/typescript/visicalc/README.md`.

### Changed — event-union types are now exported

- `emit_event_union` now writes `export type {Component}Event = ...`
  (and `export type {Component}Event = never` in the empty-emit case)
  so host applications can `import type { GridEvent } from "./Grid"`
  directly instead of redeclaring the event-union shape inline. The
  VisiCalc demo (`code/programs/typescript/visicalc/src/app/state.ts`) previously carried a
  hand-maintained copy of `GridEvent` and `FormulaBarEvent` for exactly
  this reason; it now imports them from the generated component files.
- Two new tests assert the `export` keyword is emitted in both the
  empty-emit and one-or-more-emit cases.

### Added — Grid primitive (pipeline path, UI26 §6.2)

- The moslayout `Grid` primitive now lowers to a full `<table>` with
  `<thead>`/`<tbody>` and nested `.map(...)` callbacks, replacing the
  previous placeholder `<div data-mosaic-todo="grid">` element.
- Required slot refs: `headers` and `rows`. Optional slot refs: `selected-row`,
  `selected-col`, `edit-row`, `edit-col` — when bound, each cell gets a
  conditional inline style that paints the selection / editing highlight.
- Optional emit ref: `onNavigate` — when bound, each `<td>` gets an
  `onClick={() => dispatch({ type: "...", row: r, col: c })}` handler.
- Part style attaches to the `<table>` element itself.
- 9 new tests cover: bare Grid → `<table>`, headers `.map()` for `<th>`,
  nested rows `.map()` for `<tr>` + `<td>`, onNavigate dispatch wiring,
  selected-row/col highlight expression, edit-row/col highlight expression,
  part style on table, missing-headers error, missing-rows error.
- End-to-end smoke test: a 3-file Grid component with selection slots
  and onNavigate emit compiles to a `<table>` with header `.map()`,
  body nested `.map()`, conditional cell selection style, and per-cell
  dispatch handler. Verified.

### Known limitations (deferred)

- No `column-widths` binding — column widths are flex-default. Tracked
  for a follow-up once moslayout supports per-column width arrays.
- No inline `<input>` editor inside cells when `edit-row`/`edit-col`
  matches — the host is expected to render an external editor (e.g. via
  FormulaBar) and push state back via the `edit-*` slots, matching
  UI26 §7.5.
- No `viewport-offset` virtualisation — the emitter renders all rows
  passed in the `rows` slot. Row-windowing is the host's responsibility.
- Highlight colours are hard-coded (`#264f78` selection, `#1f4f3f`
  editing). A future iteration will inline the design-token values from
  mosstyle instead.


### Added — Input primitive (pipeline path, UI25)

- The moslayout `Input` primitive now lowers to a real `<input type="text" />`
  (or `<textarea />` when `multiline: true`), replacing the previous
  placeholder `<div data-mosaic-todo="input">`.
- Bound attributes: `value={...}` from slot refs, `readOnly={...}` from
  either slot refs or `true`/`false` keyword literals, `maxLength={N}`
  from numeric props.
- `onChange` emit refs are special-cased to carry `e.target.value` as the
  dispatch payload — i.e.
  `onChange={e => dispatch({ type: "change", value: e.target.value })}`.
- `onCommit` and `onCancel` emit refs are merged into a single
  `onKeyDown` handler keyed on Enter / Escape, matching the
  UI25 §10 React generated-output example.
- 10 new tests: bare Input, multiline → textarea, value slot binding,
  readOnly slot binding, readOnly literal `true` binding, maxLength
  numeric binding, onChange payload, merged onKeyDown handler, Input
  nested inside Row, part style inlined on Input element.
- End-to-end smoke test: a 3-file `Bar` component (value + readOnly +
  onChange + onCommit + onCancel) compiles to a complete TSX file with
  the correct attributes, payload-carrying onChange handler, and merged
  onKeyDown handler. Verified.

### Known limitations (deferred to follow-up PRs)

- `placeholder: "..."` is not yet supported because moslayout's grammar
  does not yet accept string literals as prop values. Once grammar adds
  string props, the Input emitter will pick up `placeholder` for free.
- Payload-carrying emits other than `onChange` still produce void
  dispatches via the general connects-wiring path; a generic
  `connects: onX(p: text) -> emit onY(p: p)` form in moslayout will
  generalise the special-case.


### Added — connects wiring (pipeline path)

- Every moslayout prop whose value is an `EmitRef(emit_name)` now produces a
  JSX event handler attribute on the enclosing element that fires the
  matching dispatch variant. Example: a `Box (onClick: emit: onClick)`
  layout node now lowers to
  `<div onClick={() => dispatch({ type: "click" })}>...</div>`.
- 6 new tests covering: emit-ref → handler, `on`-prefix stripping on the
  type literal, multiple emit refs on one node, slot refs do NOT produce
  handlers, reserved emit name rejection, handler placement inside the
  opening tag.
- End-to-end smoke test: a minimal `Btn.mil` / `Btn.mll` / `Btn.msl`
  produces TSX that dispatches `{ type: "click" }` on click. Verified.

### Added — style inlining (pipeline path)

- The mosstyle `StyleDef` is now consumed: every layout node whose
  `part_name` matches a `part` block in the `.msl` source receives an
  inline `style={{ ... }}` JSX attribute with the resolved properties.
- kebab-case CSS property names are camelCased for React inline styles
  (`background-color` → `backgroundColor`, `font-size` → `fontSize`).
- Built-in primitive styles (e.g. `Row`'s `display: "flex"`) and
  author-declared part styles are merged into one `style={{ ... }}`
  attribute; author properties appear after built-ins so they win
  collisions (last-property-wins, mirroring CSS specificity).
- Embedded double quotes in style values are escaped to keep the JSX
  string literal well-formed.
- 8 new tests: single prop, multi prop, kebab→camel conversion, missing
  part name (no style), part name absent from style def (no style),
  built-in + author merge, `state` blocks silently ignored (TODO marked
  in the implementation for a future hover/focus PR), quote escaping.
- End-to-end smoke: a 3-file `Panel` component compiles to TSX with
  `<div style={{ display: "flex", flexDirection: "row", backgroundColor:
  "#1e1e1e", padding: "8px" }}>...</div>`. Verified.

### Added

- `pipeline::from_pipeline(&MosmodelComponent, &LayoutDef, &StyleDef)` —
  new entry point implementing UI24 (Flux event dispatch). Generates a
  TSX file with a per-component `<Name>Event` discriminated union and a
  single required `dispatch` prop, replacing the N-callback pattern of
  the legacy `ReactRenderer`. Lives alongside (does not replace) the
  legacy `MosaicVM`-driven path.
- 21 unit tests covering: event union shape, dispatch-prop-is-required,
  destructuring order, `on`-prefix stripping, camelCase param conversion,
  void emit variants, zero-emit components (`type X = never`), reserved
  emit name rejection (`dispatch`/`children`/`key`), node-slot optionality,
  primitive lowering for Box/Row/Column/Text/Image/Spacer/Scroll/Divider/
  Stack/Icon, `Text { content: @slot }` → `<span>{slot}</span>`, nested
  containers, unknown-primitive errors, and component-name-mismatch
  validation across the three IRs.
- Dependencies on `mosmodel-compiler`, `moslayout-compiler`, and
  `mosstyle-compiler` to consume their public IR types.

### Known limitations of the first-cut pipeline path

- `Grid` and `Input` primitives lower to placeholder `<div data-mosaic-todo>`
  elements; real renderers land in follow-up PRs.
- `connects` clauses are not yet wired to JSX event handlers; the
  function body renders structure but does not yet call `dispatch(...)`
  in response to clicks/keystrokes.
- mosstyle properties are not yet inlined into JSX `style={{...}}`
  objects (the `StyleDef` argument is accepted to lock the signature but
  not yet consumed).

## [0.1.0] - 2026-05-11

### Added

- `ReactRenderer` struct implementing `MosaicRenderer` to produce React
  functional components as `.jsx` strings.
- Mosaic node → JSX mapping: Box/Column/Row → `<div>` with flex styles,
  Text → `<span>`, Image → `<img />`, Spacer → `<div style={{flex:1}}>`,
  Scroll → `<div style={{overflow:'auto'}}>`, Divider → `<hr />`,
  Stack → `<div style={{position:'relative'}}>`, Icon → `<span className="icon">`,
  Grid → `<table>` with `.map()` header/row rendering.
- Slot → TypeScript prop mapping: text→string, number→number, bool→boolean,
  image→string (URL), list<T>→Array<T>, node→React.ReactNode.
- TypeScript `interface ComponentProps {}` generated from slot declarations.
- `when @slot { ... }` → `{slot && (<>...</>)}` conditional JSX.
- `each @items as item { ... }` → `{items.map((item, _idx) => (<>...</>))}`.
- camelCase conversion for all slot names and CSS properties.
- Wired into `mosaic-compile` CLI as `--backend react` (outputs `ComponentName.jsx`).
- 16 unit tests covering all node types, slots, when/each blocks, and versioning.
