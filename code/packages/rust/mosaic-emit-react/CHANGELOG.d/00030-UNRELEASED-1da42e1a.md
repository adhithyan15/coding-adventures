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

