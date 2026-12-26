# UI29 — Primitive Kernel + Userland Component Packages

**Status:** Specification (draft)
**Layer:** UI / cross-cutting (moslayout grammar + every backend emitter + package convention)
**Depends on:** UI14 (moslayout), UI24 (emit→dispatch)
**Supersedes (partial):** the monolithic Grid in UI14 §11, all of UI28 (the Cell-centric Grid v3 that lived inside each backend)

---

## 1. Why this exists

The first six React-Grid PRs (UI14 → UI28) baked one specific component
— **Grid** — directly into the React emitter as ~700 lines of bespoke
JSX-generation logic (`emit_grid_jsx`, `emit_grid_jsx_v3`, plus all the
sub-part / state-suffix / sticky-header / column-widths plumbing). The
same plumbing was about to be re-written, line-for-line and bug-for-bug,
in `mosaic-emit-swiftui`, `mosaic-emit-qt`, `mosaic-emit-webcomponent`,
and `mosaic-emit-html`.

This is the wrong split. The composition logic of Grid (walk Column
children, loop over rows, loop over columns, conditionally render an
editor for the cell being edited, substitute `row[c]` into the cell
template) is **backend-agnostic**. Only the leaf primitives — what is
a `<div>` vs a `Group` vs an `Item`; what is a `<table>` vs a
SwiftUI.Table vs a `QTableView` — are backend-specific.

The architecture this spec proposes:

```
                              ┌─────────────────────────────────────────┐
                              │  Userland component packages            │
                              │  mosaic-pkg-grid, mosaic-pkg-input,     │
                              │  mosaic-pkg-tabs, mosaic-pkg-tree, ...  │
                              │  (each: .mil + .mll + .{theme}.msl)     │
                              └─────────────────┬───────────────────────┘
                                                │ compose from
                                                ▼
                              ┌─────────────────────────────────────────┐
                              │  Kernel primitives (this spec)          │
                              │  Box Row Column Stack Text Image        │
                              │  Spacer Divider Icon  +  If For         │
                              │  HostInput HostButton HostTable         │
                              └─────────────────┬───────────────────────┘
                                                │ lowered by
                                                ▼
       ┌───────────┐  ┌──────────────┐  ┌──────────────┐  ┌──────────┐
       │ React     │  │ WebComponent │  │ SwiftUI      │  │ Qt/QML   │  ...
       │ emitter   │  │ emitter      │  │ emitter      │  │ emitter  │
       └───────────┘  └──────────────┘  └──────────────┘  └──────────┘
```

The kernel is **frozen and small** (15 primitives). Backends implement
the kernel once. Everything else — Grid, Cell, Column-as-metadata, rich
Input, Tabs, Tree, Modal, Toast, etc. — is a **userland package** in
plain moslayout source, the same shape as any user component. Authors
who don't want a Grid don't pay for it; authors who want a richer Grid
fork the package and publish their own.

This is the pattern React, Vue, SwiftUI, Compose, and every other modern
UI framework converged on: a tiny host-primitive surface, everything
else composition.

---

## 2. The kernel

### 2.1 The fifteen kernel primitives

The kernel is the *complete* set of primitives every Mosaic backend
must implement. A backend that lowers all 15 can render any Mosaic
component package.

| Primitive | Purpose | DOM lowering | SwiftUI lowering | Qt/QML lowering |
|---|---|---|---|---|
| `Box` | generic opaque container | `<div>` | `Group { ... }` | `Item { ... }` |
| `Row` | flex container, horizontal | `<div style={display:flex,flexDirection:row}>` | `HStack { ... }` | `RowLayout { ... }` |
| `Column` | flex container, vertical | `<div style={display:flex,flexDirection:column}>` | `VStack { ... }` | `ColumnLayout { ... }` |
| `Stack` | z-axis / absolute container | `<div style={position:relative}>` | `ZStack { ... }` | `Item { children: anchors.fill }` |
| `Text` | text leaf | `<span>` (or `<p>` with `block: true`) | `Text(...)` | `Text { text: ... }` |
| `Image` | image leaf | `<img>` | `Image(...)` | `Image { source: ... }` |
| `Spacer` | flex glue | `<div style={flex:1}>` | `Spacer()` | `Item { Layout.fill...: true }` |
| `Divider` | hairline rule | `<hr>` | `Divider()` | `Rectangle { height: 1, color: "#888" }` |
| `Icon` | icon glyph | `<span className="icon">` | `Image(systemName: ...)` | `Text { font.family: iconFont }` |
| `If` | conditional render *(new)* | `{cond ? <a/> : <b/>}` | `if cond { ... } else { ... }` | `Loader { active: cond; ... }` |
| `For` | iterate over a list *(new)* | `{coll.map((x, i) => <child/>)}` | `ForEach(coll, id: \.self) { x in ... }` | `Repeater { model: coll; delegate: ... }` |
| `HostInput` | native text input; a text area with `multiline: true` *(new)* | `<input type="text">` / `<textarea>` | `TextField(...)` / `TextEditor(...)` | `TextInput { ... }` / `TextArea { ... }` |
| `HostButton` | native push button *(new)* | `<button>` | `Button { ... } label: { ... }` | `Button { ... }` |
| `HostTable` | semantic data table *(new)* | `<table>` (with `<colgroup>`/`<thead>`/`<tbody>` slots) | `SwiftUI.Table { ... }` | `TableView { ... }` |
| `HostScroll` | scrollable viewport *(new)* | `<div style={overflow:auto}>` | `ScrollView { ... }` | `Flickable { ... }` / `ScrollView` |

`HostInput` also accepts `auto-focus: true`. The generated control requests
initial focus when it mounts; XAML suppresses that request when its host already
has a restored focus target, and host restoration on every backend remains
authoritative after mount. This is an entry affordance, not a persistent focus
trap: normal keyboard and pointer traversal remain platform-native. Web emitters
use the corresponding `autofocus`/`autoFocus` surface, while SwiftUI, XAML,
Compose, Flutter, and Qt use their native focus APIs.

`HostInput` also accepts `multiline: true`, which makes it the kernel's text
area (#15930). Every backend lowers it to its native multi-line control:

| Backend | Single-line (default) | `multiline: true` |
|---|---|---|
| React, HTML, Web Components | `<input type="text">` | `<textarea>` |
| SwiftUI | `TextField` | `TextEditor` |
| Qt | `TextInput` / `TextField` | `TextArea` |
| WinUI (XAML) | `TextBox` | `TextBox AcceptsReturn="True" TextWrapping="Wrap"` |
| Compose | `BasicTextField(singleLine = true)` | `BasicTextField(singleLine = false, minLines = 8)` |
| Flutter | `TextField` | `TextField(maxLines: null, textInputAction: newline)` |

Everything else the field carries — `value`, `placeholder`, `a11y-label`,
`disabled`, `read-only`, `auto-focus`, `onChange`, `onCommit`, `onCancel` —
means the same in both shapes. The one difference is the **commit key**: in a
single-line field Enter raises `onCommit`; in a text area Enter inserts a line
break, and `onCommit` is raised by **Ctrl+Enter** (Windows, Linux) or
**Cmd+Enter** (macOS, iPadOS), the accelerator UI25 §4 specified. Backends
that run on more than one platform accept either modifier everywhere rather
than sniff the platform; neither chord means anything else in a text field.
The chord is consumed, so it never adds a line break. The payload follows the
single-line rule: a text-payload `onCommit` carries the field's current text.

| Backend | Text-area commit |
|---|---|
| React, Web Components | `keydown`: `e.key === "Enter" && (e.ctrlKey \|\| e.metaKey)`, then `preventDefault()` |
| HTML | `data-on-commit` plus `data-commit-key="mod+Enter"`; the generated `main.js` binds it as above |
| SwiftUI | `_MosaicCommitChord`: `onKeyPress` on Return / keypad Enter with `.command` or `.control`, behind `#available(macOS 14, iOS 17)`; on macOS 13 / iOS 16 there is no chord |
| Qt | `Keys.onPressed` on the `TextArea`: `Key_Return`/`Key_Enter` with `ControlModifier \| MetaModifier` (Qt swaps the two on macOS) |
| WinUI (XAML) | `PreviewKeyDown` (a `KeyDown` handler never sees Enter on an `AcceptsReturn` box) with Control down; `e.Handled = true` |
| Compose | `Modifier.onPreviewKeyEvent`: KeyDown `Enter`/`NumPadEnter` with `isCtrlPressed \|\| isMetaPressed` |
| Flutter | `CallbackShortcuts` around the `TextField`: `SingleActivator(enter / numpadEnter, control: true)` and `meta: true` |

The chord needs a hardware keyboard; a soft keyboard's Return key stays the
line break, so a touch-only text area still wants a visible commit button (as
`DraftEditor`'s Save). `multiline: false` is the default spelled out.

*History:* #15930 first made `multiline` a kernel text area and, because no
backend had built the accelerator, reported `onCommit` on one as
`interaction.multiline-commit-unbound`. That report is gone now that every
backend lowers the chord.

This is the multiline capability UI29-3 counted on when it declined a separate
`HostTextarea`, and it is what lets the legacy UI25 `Input` retire (U29-X1):
`Input ( multiline : true )` and `HostInput ( multiline : true )` now lower
identically. The last three packages that used the primitive form of the
legacy `Input` (`DraftEditor`, `Notes`, `SpiceWorkbench`) now use
`HostInput ( multiline : true )`, so no `.mll` in the repository uses the
legacy `Input` primitive any more (bare `Input` inside the toolkit is the
toolkit's own userland component). What remains for U29-X1 is deleting the
emitter paths.

`HostInput`'s portable `a11y-label` is its explicit accessible name. Literal
and slot-backed values must reach each backend's native naming surface:
`aria-label` on web inputs, `Accessible.name` on Qt, `Semantics.label` on
Flutter, Compose `contentDescription`, SwiftUI `.accessibilityLabel`, and
WinUI `AutomationProperties.Name`. A backend must report a native-complete
degradation rather than silently discard an authored name it cannot lower.

`placeholder` follows the same rule. It is ghost text, so it is often data a
host supplies (a localised hint, the toolkit `Input`'s own `placeholder`
slot), and a literal, a slot, a `For` binding and an expression must all reach
the native placeholder surface, in both the single-line and the text-area
shape:

| Backend | Single-line | `multiline: true` |
|---|---|---|
| React | `placeholder="…"` / `placeholder={x}` | same, on `<textarea>` |
| Web Components | `placeholder="${escapeHtmlAttribute(x)}"` | same, on `<textarea>` |
| HTML | `placeholder="{{x}}"` | same, on `<textarea>` |
| SwiftUI | `TextField` title, `String(describing: x)` for a bound value | a `Text(verbatim:)` overlay while the value is empty, and the fallback `.accessibilityLabel` |
| Qt | `placeholderText: x` | same, on `TextArea` |
| WinUI (XAML) | `PlaceholderText="{x:Bind X, Mode=OneWay}"` | same |
| Compose | the `decorationBox` placeholder `Text` | same |
| Flutter | `InputDecoration(hintText: x)` | same |

React, Web Components, SwiftUI and Flutter read literals only until the
slot-bound placeholder fix, so a bound placeholder vanished on those four
with no degradation reported. A name that is not an identifier in the target
language is an `UnsafeSlotName` error, never spliced into source. Qt, which
already bound a slot, quoted a bare `For` binding as text and turned an unsafe
name into `placeholderText: ""` until EM-14; it now does as the others do.

`HostNumberInput` takes `placeholder` the same way, through the same helper
on each backend:

| Backend | `HostNumberInput` placeholder |
|---|---|
| React | `placeholder="…"` / `placeholder={x}` on `<input type="number">` |
| Web Components | `placeholder="${escapeHtmlAttribute(x)}"` |
| HTML | `placeholder="{{x}}"` |
| SwiftUI | the `TextField(_:value:format:)` title, `String(describing: x)` for a bound value |
| Qt | `placeholderText: x` on the `TextField` |
| WinUI (XAML) | `NumberBox PlaceholderText="{x:Bind X, Mode=OneWay}"` |
| Compose | **not lowered, by decision** (below) |
| Flutter | `InputDecoration(hintText: x)` |

React, SwiftUI, Flutter and Qt read a literal only on the number field until
EM-14, so `mosaic-pkg-toolkit`'s `NumberInput` (`placeholder : slot:
placeholder`) lost its placeholder on those four, unreported.

Compose is the one backend that lowers no number placeholder, and it reports
none. That is a decision, not a drop: Compose's number field is a
`BasicTextField` whose text is always the bound number's `toString()` (`0.0`
when no value is bound), so the field is never empty and a placeholder has no
state in which to show. A degradation report would mark every number field
that carries a placeholder (Engram's Deck options has ten) as degraded for a
state the field cannot enter. If the Compose field ever gains an empty state,
such as a nullable value, it must lower the placeholder as `HostInput` does.
`host_number_input_placeholder_is_omitted_because_the_text_is_never_empty`
pins the omission together with the `toString()` it rests on.

`HostButton` takes its content from `label`. Children nested inside a
`HostButton` are **not** a portable content model yet: only XAML and HTML
render them, and only when no `label` is set. Every other backend lowers the
button from `label` alone. The analyzer reports such a subtree as
`composition.button-children-unimplemented` (#15921) rather than letting it
disappear. Until children pass-through is specified for `HostButton`, give the
button a `label` and put richer content beside it, as the toolkit's
`RecordList` does.

`HostButton.a11y-label` follows the same rule without replacing the authored
visual `label` or the platform button role. Literal, slot-bound, keyword-bound,
and expression-bound names must remain live in repeated rows and lower to
`aria-label`, Qt `Accessible.name`, Flutter `Semantics.label`, Compose
`contentDescription`, SwiftUI `.accessibilityLabel`, or WinUI
`AutomationProperties.Name` as appropriate.

`HostButton.selected` is the button's application-owned selected state: whether
it is the current option of a set. It is specified in
[UI86](UI86-hostbutton-selected.md), including why it lowers to `aria-pressed`
on the web, why XAML emits a `ToggleButton`, and why group arrow-key traversal
is a separate primitive.

### 2.2 Inclusion criteria

A primitive belongs in the kernel iff:

1. **Every host platform has a native equivalent.** Not "can be
   simulated"; *natively provides*. `<input>`, `TextField`,
   `TextInput`, etc. all exist as platform primitives because IME,
   selection, focus, accessibility, and screen-reader integration are
   not feasible to re-build at the moslayout level.
2. **No reasonable composition exists.** If `Foo` can be built from
   `Bar` + `Baz`, it doesn't belong in the kernel.
3. **It is semantically irreducible.** `Table` is in the kernel because
   accessibility tools (VoiceOver, NVDA, JAWS) and screen readers
   require `<table role="grid">` semantics to be present *as a table*,
   not synthesised from `Box`/`Row`/`Column`. A "fake table" made of
   divs is a fundamental accessibility regression.

### 2.3 What is *not* in the kernel

Examples of components that look kernel-ish but are not:

- **Grid** (the spreadsheet-style data grid). Composition of
  `HostTable` + `For` + `If` + `Cell`. Lives in `mosaic-pkg-grid`.
- **Cell** (one editable spreadsheet cell). Composition of `Box` + `If`
  + `Text` + `HostInput`. Lives in `mosaic-pkg-grid` (or any other
  package that wants a Cell).
- **TextField with floating label / validation**. Composition of
  `HostInput` + `Text` + `If`. Userland.
- **Modal / Dialog**. Composition of `Stack` + `Box` + portal mechanism
  (which is itself a primitive or a host service; TBD).
- **Tabs**. Composition of `Row` + `For` + `HostButton` + state.
- **Carousel, Tree, Tabs, Toast, Drawer, Accordion, Tooltip**. All
  userland packages.

The litmus test: if you can write the component's `.mll` file using
*only* kernel primitives, it doesn't belong in the kernel.

The test is about what the composition *loses*, not whether it compiles. A
checkbox is a `HostButton` underneath and is still in the kernel (UI29-2),
because the role and the keyboard semantics are not composable. A navigation
pane beside a detail area is two `Column`s underneath and is in the kernel for
the same reason ([UI29-6](UI29-6-host-navigation-split.md)): the platform's own
adaptive collapse and the landmark structure are not.

### 2.4 The kernel is versioned and frozen

Once a kernel primitive ships, its slot/emit surface is **stable**.
Adding a primitive requires a new spec (UI29-1, UI29-2, ...) and a
compatibility check across every backend. The set is intended to grow
*slowly* — perhaps one or two primitives per year — and never shrink.

This is the same discipline React applies to host components and the
JSX runtime: `<div>` doesn't change. Userland code depends on it.

### 2.5 The closed node and prop roster (#23294)

A layout is checked against a **closed roster**: every node tag, and every
prop name on a node, must be listed here, or be part of the interface of
the component a node mounts. Anything else is a compile error naming it
and suggesting the nearest valid name. A misspelt prop was accepted before
and its value silently dropped.

**Node tags.** A tag is one of the kernel tags below; a package reference
`pkg::P::C` (the package resolver finds it, UI34); or the name of a
component exported by the layout's own package (UI34 §5). Anything else is
`UnknownPrimitive`. A bare tag that is both a
kernel name and an export of the enclosing package (`Column` inside a package
that exports a `Column`) is an error naming both readings; the component is
written `pkg::P::Column`. A component's own name in its own layout is the
primitive, since it cannot mount itself. For that to be sound, a layout
compiled for component `C` must be written `layout C`; any other header is
refused, naming both.

**Props of a kernel tag.** A prop is accepted on a tag if it is in the
tag's row, or:

- the tag is not `For`, `If` or `Else`, and the prop is one of the *bound
  style* props of UI36 (`width`, `height`, `min-width`, `max-width`,
  `min-height`, `max-height`, `background`) or a UI28-1 state predicate
  `state-when-<state>` (`<state>` not empty). The node must have a part name.
  The package artifact builder checks `<state>` twice: it must be a built-in
  state or a value of a `one-of` slot of the component whose layout writes it
  (styled or not), and, after dependency layouts and styles are merged, the
  part's `.msl` must declare `state <state>` (skipped by a build with no
  styled part at all);
- the node is a generic container (`Box`, `Row`, `Column`, `Stack`, `Text`,
  `Image`, `Spacer`, `Divider`, `Icon`, `Scroll`, `HostScroll`), its first
  `onClick` or `onTap` is an `emit:` whose `.mil` emit declares parameters,
  and the prop is named after one of them and is not itself an `emit:`
  (UI37). With no interface descriptor the parameters are unknown, so any
  prop that is not an `emit:` is accepted on such a node.

The table is the roster. `moslayout-compiler` holds the same data in
`NODE_ROSTER`, and its `roster_spec` test fails when the two differ.

<!-- roster:begin -->
| Tag | Own props |
|---|---|
| `Box` | `onClick` `onTap` `a11y-hidden` `a11y-role` `table-cell-role` |
| `Row` | `onClick` `onTap` `a11y-hidden` `a11y-role` |
| `Column` | `onClick` `onTap` `a11y-hidden` `a11y-role` |
| `Stack` | `onClick` `onTap` `a11y-hidden` `a11y-role` |
| `Spacer` | `onClick` `onTap` `a11y-hidden` `a11y-role` |
| `Divider` | `onClick` `onTap` `a11y-hidden` `a11y-role` |
| `Scroll` | `onClick` `onTap` `a11y-hidden` `a11y-role` |
| `Text` | `content` `font-size` `a11y-label` `a11y-hidden` `a11y-role` `table-cell-role` `onClick` `onTap` |
| `Image` | `source` `onClick` `onTap` `a11y-hidden` `a11y-role` |
| `Icon` | `glyph` `source` `name` `aria-label` `content-description` `onClick` `onTap` `a11y-hidden` `a11y-role` |
| `Path` | `kind` `cx` `cy` `r` `x1` `y1` `x2` `y2` |
| `For` | `each` `as` `index` |
| `If` | `when` |
| `Else` | |
| `HostInput` | `value` `placeholder` `disabled` `read-only` `auto-focus` `multiline` `max-length` `a11y-label` `font-size` `onChange` `onCommit` `onCancel` `onFocus` |
| `Input` | `value` `placeholder` `disabled` `read-only` `auto-focus` `multiline` `max-length` `a11y-label` `font-size` `onChange` `onCommit` `onCancel` `onFocus` |
| `HostButton` | `label` `a11y-label` `disabled` `selected` `font-size` `onClick` `onTap` |
| `HostTable` | `a11y-label` `dir` `focusable` `font-size` `selected-row` `selected-col` `total-rows` `viewport-offset` `onViewportRows` `onViewportShift` |
| `HostTableColGroup` | |
| `HostTableHead` | |
| `HostTableBody` | |
| `HostTableFoot` | |
| `Col` | |
| `HostScroll` | `axis` `onClick` `onTap` `a11y-hidden` `a11y-role` |
| `HostDialog` | `open` `modal` `title` `dismiss-on-backdrop` `onOpen` `onClose` |
| `HostSurface` | `content` |
| `HostCheckbox` | `checked` `disabled` `indeterminate` `label` `onToggle` |
| `HostRadio` | `checked` `disabled` `group` `label` `value` `onSelect` |
| `HostLink` | `href` `label` `external` `target` `onActivate` |
| `HostTooltip` | `text` |
| `HostNumberInput` | `value` `placeholder` `disabled` `min` `max` `step` `onChange` |
| `HostSlider` | `value` `min` `max` `step` `disabled` `a11y-label` `onChange` `onCommit` |
| `HostSwitch` | `label` `checked` `disabled` `onToggle` |
| `HostDraggable` | `drag-key` `drag-kind` `drag-label` `drag-disabled` `disabled` `onDragStart` `onDragEnd` |
| `HostDropTarget` | `drop-key` `accepts` `drop-disabled` `disabled` `onDrop` `onDropHover` `onDragEnter` `onDragLeave` |
| `HostNavigationSplit` | `pane-title` `pane-width` `collapse` |
| `HostProgressRing` | `value` `a11y-label` |
<!-- roster:end -->

`Input` is the older spelling of `HostInput`, which every backend still
lowers. A row lists what at least one emitter reads (a backend may still
ignore one). Props an earlier spec names
that no emitter reads are **not** in the roster, so writing one is an
error instead of a silent drop: UI14's `direction`, `align`, `justify`,
`wrap`, `grow`, `shrink`, `clip`, `focusable` and `connects` on layout
containers; UI31's `edit-row`, `edit-col`, `sticky-header`, `total-height`,
`onNavigate` and `onCellEdit` on `HostTable`; UI39's `start-angle` and
`end-angle` (no backend draws `arc`). Each returns with its first lowering.
The one exception is `HostSwitch`, whose UI38 props are registered ahead of
its lowering (the whole node is reported unimplemented, so nothing is
dropped unnoticed). `slot:` on `Text` or `Image` and `src:` on `Image` are
refused with "write `content:`" or "write `source:`". `Scroll` has no props
of its own.

**Component call sites.** The props of a `pkg::P::C` (or sibling) node must
each be a slot or an emit of `C`'s `.mil`, in its declared spelling. The
layout compiler cannot see that interface; the package resolver checks it
(`UnknownSlotBinding`, UI34 §7).

---

## 3. New grammar — `If`, `For`, and expression syntax

The current moslayout grammar (UI14) has no conditionals, no loops,
and no expression syntax. Slot binding is the only mechanism for
runtime data flow. This was acceptable while every "interesting"
component was bespoke-coded in Rust, but for userland components to be
expressive enough to subsume Grid+Cell+Input+etc., the grammar must
gain three additions.

### 3.1 `For (each: <expr>, as: <name>, index: <name>?) { <children> }`

Iterate over a list. Binds two names into the body scope. The bindings
sit inside parentheses — the same shape every other primitive uses for
its props, e.g. `Grid (headers: ..., rows: ...)`. Earlier drafts of this
spec showed a paren-less form, but the implementation in U29-G1 (#3622)
landed paren-required for grammar consistency: a `For` node is still
just a regular `node` per the moslayout grammar, with no special parser
rule.

```moslayout
For (each: slot: viewport-rows, as: row, index: r) {
  Row [data-row] {
    For (each: slot: columns, as: col, index: c) {
      Cell [body] (
        value: row[c],
        editable: slot: editable,
        is-editing: ( r == editRow && c == editCol ),
      )
    }
  }
}
```

Lowering:

- React: `{coll.map((row, r) => <Row ...>{coll2.map((col, c) => <Cell.../>)}</Row>)}`
- SwiftUI: `ForEach(Array(coll.enumerated()), id: \.offset) { (r, row) in ... }`
- Qt/QML: `Repeater { model: coll; ... }`
- HTML (static): unrolled at compile time when the list is a literal;
  for slot-driven lists, the static HTML output uses an iteration
  template the host runtime expands.

The `index:` binding is optional. When omitted, only `as:` is bound.

Each of `each:`, `as:` and `index:` appears at most once (#22424). A
second one is an error (`InvalidPrimitiveUsage`): a loop iterates one
collection and binds one element and one index, and no emitter gives a
repeated binder a meaning. The analyzer used to accept repeats. Each
repeated binder then cost the inliner's hygiene pass a walk of the
loop's body, and every scope inside the loop held every binder: P
binders over N nodes cost O(P × N). With the rule, a scope holds at most
two names per enclosing loop.

The two names of one loop must also differ **as emitters bind them**
(camelCase-first-lower, §3.4). Both become parameters of one function, so
`as: note-type , index: noteType` would emit `(noteType, noteType) => …`,
a syntax error in JavaScript that the author only sees at the consumer's
build. `as: row , index: row`, `as: row , index: Row` and
`as: a-b , index: aB` are the same mistake. The analyzer refuses each with
`InvalidPrimitiveUsage`, naming both names as written and the one name they
bind. Names in different loops are unaffected: an inner loop may bind a name
its outer loop holds.

### 3.2 `If (when: <expr>) { <then> } Else { <else>? }`

Conditional render. As with `For`, the `when:` binding sits inside
parentheses — paren-required matches U29-G2 (#3623). `Else` is a
sibling primitive that must immediately follow an `If`; the analyzer
enforces this in `validate_node`.

```moslayout
If (when: ( editable && isEditing )) {
  HostInput (value: slot: value, onCommit: emit: onCommit)
}
Else {
  Text (content: slot: value)
}
```

The `Else` block is optional. `If`+`Else` chain by parsing two
consecutive nodes (no special chained parser rule); `Else If` is
rewritten by the parser to a nested `Else { If ... }`.

Lowering:

- React: `{cond ? (<HostInput.../>) : (<Text.../>)}`
- SwiftUI: `if cond { HostInput(...) } else { Text(...) }` (Swift's
  view-builder if/else)
- Qt/QML: `Loader { active: cond; sourceComponent: ... }` with a
  secondary loader for the else branch
- HTML (static): when `cond` is a literal, one branch is emitted; when
  `cond` is slot-driven, the static output includes a placeholder the
  host runtime resolves

### 3.3 Expression grammar

A new `expr` non-terminal supplies the values consumed by `For each:`,
`If when:`, and any slot binding that needs more than a slot reference.

```ebnf
expr        ::= or_expr
or_expr     ::= and_expr ('||' and_expr)*
and_expr    ::= eq_expr ('&&' eq_expr)*
eq_expr     ::= rel_expr (('==' | '!=') rel_expr)?
rel_expr    ::= unary    (('<' | '<=' | '>' | '>=') unary)?
unary       ::= '!' unary | primary
primary     ::= literal | slot_ref | name_ref | field_access | index_access | paren
slot_ref    ::= 'slot:' NAME                  // a whole prop value only (§3.4)
name_ref    ::= NAME                          // For-bound name or own slot (§3.4)
field_access::= primary '.' NAME              // col.key, row.cells
index_access::= primary '[' expr ']'          // row[c], grid[r][c]
                                              // field_access is parsed but
                                              // always refused (§3.4)
paren       ::= '(' expr ')'
literal     ::= NUMBER | STRING | 'true' | 'false'
```

**Deliberately excluded from v1:** arithmetic (`+`/`-`/`*`/`/`),
string concatenation, function calls, ternary `?:`. We add them when
a userland component actually needs them; speculative grammar is
expensive across five backends.

**Type checking:** the expression grammar is dynamically typed at the
moslayout level — type errors surface in the target language (React's
type checker, Swift's, etc.). A future PR can layer a moslayout-level
type system.

### 3.4 Scoping rules

- `For`'s `as:` and `index:` bindings are visible only inside the
  immediate body. Nested `For`s shadow.
- `If when:`'s expression sees the surrounding scope but does not bind
  new names.
- **A bare name resolves lexically, innermost scope first** (backlog
  6f1m). A bare NAME — a `name_ref` in an expression, or a bare prop
  value such as `Text ( content: title )` — means, in this order (in an
  expression only its camelCase spelling is admitted; see "Every
  identifier in an expression resolves" below):
  1. the `as:` or `index:` binding of the nearest enclosing `For` that
     binds it, matched exactly as written. A loop binding therefore
     shadows a slot of the same name inside the loop body, and only
     there;
  2. otherwise, a slot of the component whose layout contains it, in
     its declared kebab-case spelling or its camelCase form
     (`display-name` / `displayName`). This is the same reference as
     `slot: title`: when the component is a package component that a
     consumer mounts, the inliner substitutes the call site's binding
     (or the slot's default) for it exactly as it does for
     `slot: title`, so no backend ever sees the callee's slot name.
  An own slot shadows nothing outside its component: after inlining,
  the callee's slot names are gone, and the consumer's names mean what
  they mean in the consumer.

  Inlining is **hygienic**. A value the consumer binds at a call site
  (`pkg::lib::Card ( title: row )`, inside the consumer's own
  `For ( …, as: row )`) and the children the consumer passes into a
  child mount are resolved in the *consumer's* scope, and a `For`
  inside the callee never captures them. When a callee `For` binding
  has the same name as a consumer name that inlining would place in
  its body, the inliner renames that callee binding, and every use of
  it in the loop body, to a fresh name (`row` → `row-in1`, written `rowIn1` in an expression). A loop
  binding that captures nothing keeps its authored name, so output
  changes only where it was previously wrong.

  Positions where a bare NAME is a literal, not a name, are never
  resolved or rewritten: `true` / `false`; an enum value in a
  `moslayout_compiler::KEYWORD_LITERAL_PROPS` position (`tone: calm`
  where the prop is an enum, `axis: horizontal`, `a11y-role: heading`);
  a `For`'s `as:` / `index:` binder itself; and, at a component call
  site, a declared value of the mounted component's `one-of` slot
  (UI34 §5 "Callee scope").
- Slot references (`slot: foo`) always resolve to the host component's
  slot, never to a `For`-bound name.
- A `For`-bound name and a slot of the same name is a **shadow
  warning** in the compiler. (Slots win? `For` wins? — picked by the
  spec PR that lands the resolver.) **Resolved: `For` wins.** Inside
  the loop body the bare name is the loop variable, on every backend
  (UI34 §5 "Bindings"; each emitter's lexical scoping gives the same
  answer). No warning is emitted yet.
- **A bare name must be bound** (backlog 6f1p). A bare NAME prop value
  (`Text ( content: hello )`, a `LayoutPropValue::Keyword`) in a
  name-reference position is a `name_ref`, and every backend lowers it
  to a variable read (React `{hello}`, SwiftUI `_mosaicText(hello)`,
  Web Components `this.hello`, …). So the layout validator requires it
  to name one of:
  1. an `as:` or `index:` binding of an enclosing `For` in the same
     layout (nested `For`s included; matched exactly as written), or
  2. a slot of the component's own `.mil`, in its declared kebab-case
     spelling or its camelCase form (`display-name` / `displayName`).

  The match is exact: the written word is never case-folded first, so
  `selected-Index` or `SelectedIndex` for the slot `selected-index` is
  `UnboundName` with a suggestion (#23294). Emitters camelCase what they
  lower, so a case-folding check accepted names the author never declared.

  Anything else is the compile error `UnboundName`, naming the
  component, the bare name, the prop and the node path
  (`Column[root] > For#2 > Text[cell]`), and suggesting the three fixes:
  declare `slot hello : …` in `<Component>.mil`, bind it with
  `For ( …, as: hello )`, or quote it as the string literal `"hello"`.
  Before this rule the validator accepted such a name and each backend
  failed late and differently: `tsc`/`swiftc`/`kotlinc`/`dart analyze`
  errors, or a runtime `ReferenceError` that blanked the whole Web
  Component.

  Positions that are **not** name references are exempt, exactly the
  ones the package resolver's `check_callee_scope` exempts (UI34 §5
  "Callee scope"), so the two never disagree:
  - `true` / `false`, anywhere;
  - a `moslayout_compiler::KEYWORD_LITERAL_PROPS` position (enum props
    such as `HostScroll ( axis: both )`, `Text ( a11y-role: heading )`);
  - the props of `For` (`as:`/`index:` are binders; a bare `each:` is
    already checked against the loop scope by the `For` rule), `If`
    (`when:` rejects a bare name outright) and `Else`;
  - the props of a component call site (any tag that is not a kernel
    primitive, `pkg::P::C` or a local component). A bare value there
    may be one of a callee `one-of` slot's declared values, which only
    the callee's interface can tell; the layout validator never sees
    that interface. A package call site is still covered: the
    artifact builder re-runs this validator on the inlined tree against
    the consumer's interface, where a value that was not a declared
    `one-of` value sits in the callee's primitives as a bare name of
    the consumer's scope; inside a package layout the resolver checks
    call-site values against the mounted component's slots.

  When the layout is compiled without an interface (`validate(def,
  None)`), slots are unknown and the rule is skipped, as `UnknownSlot`
  is.
- **Every identifier in an expression resolves** (issue #23011). The
  same validator reads the text of every expression (`( bodies[i] )`,
  `when: i == selectedIndex`), on every node, control-flow nodes and
  component call sites included (an expression is evaluated in the
  scope of the layout that writes it, never the callee's).

  **Only the bound spelling is admitted.** Every emitter binds a slot or a
  loop variable as its camelCase-first-lower form (`selected-index` →
  `selectedIndex`, `note-type` → `noteType`, `Label` → `label`, `I` → `i`)
  and copies expression text as written. So `( selected-index )` in React
  is `selected - index`, and `( Label )` reads nothing. An identifier in an
  expression must therefore already be in that form:

  | written | must be | else |
  |---|---|---|
  | `name` | `true` / `false`; or the camelCase-first-lower form of a slot or of an `as:`/`index:` binding of an enclosing `For` | `UnboundName`; if only the spelling is wrong it says which to write |
  | `slot: name`, `emit: name`, `layout: name`, `pkg: name` | nothing: these are prop-value forms, not operands | `InvalidPrimitiveUsage` |
  | `.name` | nothing: no slot shape and no loop binding has members | `UnboundName` |
  | a string literal anywhere inside `[ … ]` | nothing: it is a member read spelt as an index (`bodies["length"]`, `bodies[0 \|\| "x"]`) | `UnboundName` |

  A loop binds one variable, in that form: `index: I` binds `i`, and `I`
  is unbound. `as: Title` binds `title`, which therefore shadows a slot
  `title` inside the loop, in the check as in the emitted code.

  `slot: name` and `emit: name` stay legal as a whole prop value
  (`label: slot: title`). Inside an expression, parentheses included,
  they would be copied into the output (`slot : title` is not JavaScript),
  so they are refused; write the camelCase name.

  A `For`'s own `each:` expression is outside the loop: it does not see
  that loop's `as:`/`index:`. A string literal outside brackets and a
  number are literals.

  The built-in names are `true` and `false` and nothing else: the
  grammar has no calls, and no emitter defines a global an expression
  may read.

  For a package component the resolver looks for the free names first
  (between `analyze` and `validate`), so they are still reported as
  `UndeclaredExpressionIdentifier` with the package and component; the
  validator then refuses the rest, wrong spellings among them. The
  resolver's hygiene rename writes the camelCase form of a renamed binder
  into expressions.

  The diagnostic names the identifier, the expression, the prop and the
  node path, and, when a declared slot or binding in scope is within
  `max(1, length / 3)` edits (a swap of neighbours counts as one),
  suggests it. `UnboundName` reports share one cap of 100 per layout.

  What this cannot catch: a typo that spells another name already in
  scope (`header` → `headers` inside `For ( …, as: header )` over a
  `headers` slot), and a one-character name replaced by a digit
  (`bodies[i]` → `bodies[1]`), which is a number. Those are type and
  meaning errors, not unresolved names.
  Changing only the case of a binder's first letter in its declaration
  (`index: i` → `index: I`) is not a typo at all: the emitted code is the
  same.

### 3.5 Grammar fits the existing parser

These additions are scoped to add three new productions (`for_node`,
`if_node`, `expr`) and an extension to `prop_value` to accept an
`expr` where today it accepts a slot/keyword/string/number/emit. The
existing primitive-tag-as-`NAME` rule is unchanged: `For` and `If` are
just two more primitive names.

---

## 4. Component packages

### 4.1 Package shape

A component package lives at `code/packages/mosaic/mosaic-pkg-{name}/` and
follows the same three-file convention as a normal Mosaic component,
plus a manifest:

```
code/packages/mosaic/mosaic-pkg-grid/
├── mosaic-package.toml        // manifest
├── README.md
├── CHANGELOG.md
├── src/
│   ├── Grid.mil
│   ├── Grid.mll
│   ├── Grid.dark.msl
│   ├── Grid.light.msl
│   ├── Cell.mil
│   ├── Cell.mll
│   ├── Cell.dark.msl
│   ├── Cell.light.msl
│   ├── Column.mil               // metadata-only
│   └── Column.mll
└── tests/
    └── grid_compiles_to_react.rs  // smoke test per backend
```

(All `mosaic-pkg-*` component packages live grouped under `code/packages/mosaic/` —
previously they sat directly under `code/packages/`, alongside the per-language
directories like `code/packages/rust/`; they were moved into their own directory
for the same reason every other same-topic package family gets one.)

### 4.2 Manifest

```toml
# mosaic-package.toml
[package]
name = "mosaic-pkg-grid"
version = "0.1.0"
description = "Spreadsheet-style data grid built on UI29 kernel primitives"
license = "MIT OR Apache-2.0"

[components]
exports = ["Grid", "Cell", "Column"]

[dependencies]
# No other packages — this one is built only from UI29 kernel primitives.
# A future mosaic-pkg-grid-pinned-columns might list `mosaic-pkg-grid = "0.1"`.

[styles]
# Optional. A safe package-relative schema-v1 palette supplies this package's
# defaults without requiring each consuming application to pass a CLI flag.
token_palette = "tokens/grid.json"

[app]
# Optional. When both values are present, desktop project shells open at this
# logical-pixel size. Browser and mobile shells ignore desktop window metadata.
initial-window-width = 1280
initial-window-height = 900

[kernel]
version = "1"      // declares which UI29 kernel revision the package targets
```

The manifest is the single source of truth for which components a
package exposes. The compiler resolves `Grid` (in another `.mll`'s
node tag) by looking up which package declares it in `exports`.

Package token palettes are scoped defaults, not ambient global mutation. A
dependency palette styles that dependency and its transitive package
components. The consuming package's palette overrides dependency values, and
an explicit application/CLI palette has final precedence. Backend overrides
inside each schema-v1 palette are selected before the layers are combined.

`[app]` is optional and describes the generated application shell, not a
component's layout. `initial-window-width` and `initial-window-height` are a
pair: authors provide both or neither, and each must be an integer from 1
through 2,147,483,647 so every target window API can represent it.
Desktop shells that own a resizable window (Compose, Qt, SwiftUI, XAML, and
Electron) translate the pair to their native initial-size API. Browser shells
and mobile-only launches keep their platform defaults.

### 4.3 Compiling a package

`mosaic-compile pkg <path>` produces, per target backend, a
package-shaped artifact:

- React: a directory of `.tsx` files plus an `index.ts` re-export
  (`mosaic-pkg-grid/dist/react/{Grid.tsx, Cell.tsx, Column.tsx, index.ts}`)
- SwiftUI: a Swift package (`Package.swift` + `Sources/`)
- Qt/QML: a `.qmldir` + per-component `.qml` files
- HTML: a static-HTML snippet bundle
- WebComponent: one file registering all custom elements

Hosts depend on the *compiled artifact*, not the source — packages
ship pre-compiled per-backend output the same way npm/SwiftPM/etc.
ship pre-compiled libraries today. (A source distribution path is also
possible but out of scope for v1.)

### 4.4 Resolving a component reference

When a user's `.mll` contains `Grid (rows: slot: data, ...)`, the
compiler:

1. Looks up `Grid` in the user component's manifest dependencies
2. Verifies `Grid` is in that package's `exports`
3. Reads the package's compiled artifact for the active backend
4. For backends with native composition (React, SwiftUI, QML), emits
   a component-reference (`<Grid rows={data} />` / `Grid(rows: data)`)
5. For backends without (static HTML), inlines the package's lowered tree

The result: backends never see the word "Grid". They see kernel
primitives and component references whose definitions also reduce to
kernel primitives.

### 4.5 Userland packaging conventions

A package may depend on other packages. `mosaic-pkg-data-grid-pro` can
extend `mosaic-pkg-grid` by re-exporting it and adding `PinnedColumn`,
`ColumnGroup`, etc. as new components. Dependency resolution follows
the same shape as Cargo / npm: semver, lockfile, transitive deps.

The deliberate consequence: the Mosaic ecosystem is a normal package
ecosystem. Anyone can publish a component package. The framework
core (this repo) ships only the kernel and a tiny set of
reference-implementation packages — likely `mosaic-pkg-grid` and
`mosaic-pkg-input` — so demos can show the architecture working
without forcing the kernel to absorb them.

---

## 5. Migration: what happens to the existing code

### 5.1 The current React Grid v3 code (PR #3603, merged)

The `emit_grid_jsx`, `emit_grid_jsx_v3`, `emit_input_jsx`,
`emit_cell_jsx_standalone`, `emit_column_jsx_standalone`, and
`build_grid_cell_style_expr` functions in `mosaic-emit-react/pipeline.rs`
become **dead code** once the kernel emitter + component resolution
ship. They are removed in a sweep PR (UI29-cleanup) after the first
userland package proves the architecture end-to-end.

The interim: while both code paths exist, the Grid/Cell/Column/Input
tags in `.mll` files continue to hit the bespoke React lowering. New
demos opt into the userland-package path by:

1. Adding a manifest dependency on `mosaic-pkg-grid`
2. Compiling with `mosaic-compile --kernel-only` (or whatever flag the
   resolver uses to refuse-bespoke-lowerings)

### 5.2 code/programs/typescript/visicalc

The VisiCalc demo migrates as part of proving `mosaic-pkg-grid`. Its
`Grid.mil`/`Grid.mll`/`Grid.dark.msl` files are *deleted* — they are
replaced by an import of `mosaic-pkg-grid`'s `Grid` component, used
by reference in the demo's top-level layout. The demo's host code
(`App.tsx`, the reducer) is unchanged.

### 5.3 mosaic-emit-webcomponent and mosaic-emit-html

These two backends still use the legacy single-file `.mosaic` source
path; they were never ported to the three-language pipeline. Under
UI29 they get a fresh pipeline implementation that targets the kernel
directly. Their old bespoke Grid lowerings (the `case "Grid"` arms in
`lib.rs`) are removed at the same time.

### 5.4 SwiftUI and Qt skeletons (PRs #3607, #3608)

These two crates currently support `Box`, `Row`, `Column`, `Text`,
`Spacer`, `Image`, `Divider`, `Icon`. Under UI29 they grow `Stack`,
`If`, `For`, `HostInput`, `HostButton`, `HostTable`, `HostScroll` —
six more primitives each, one PR per primitive (or one PR per
backend covering several).

Once both skeletons have full kernel coverage, the `--backend swiftui`
and `--backend qt` flags wire into `mosaic-compile` (was WB6;
renumbers to U29-CLI).

### 5.5 Flutter conditional layout context

The Flutter backend represents a conditional branch with multiple widgets as a
`Column`. Those widgets are direct children of the introduced `Column`, so
their lowering must reset any direct-`Row` or direct-`Stack` context inherited
by the `If` node. When such a multi-widget conditional is itself a direct child
of a `Row` and has no explicit branch `flex-grow`, the emitted ternary is
wrapped in `Flexible` so the branch `Column` receives a finite horizontal
constraint, provided that the containing `Row` is not itself being
shrink-wrapped as a non-flex child of another `Row`. An explicit branch
`flex-grow` continues to emit `Expanded` with the authored flex value.

---

## 6. Implementation roadmap

| ID | Work | Depends on |
|---|---|---|
| U29-0 | This spec | — |
| U29-G1 | moslayout grammar: `For each: as: index: { ... }` | U29-0 |
| U29-G2 | moslayout grammar: `If when: { } else { }` | U29-0 |
| U29-G3 | moslayout grammar: `expr` non-terminal | U29-0 |
| U29-R1 | mosaic-compile: package manifest + `mosaic-package.toml` parser | U29-0 |
| U29-R2 | mosaic-compile: component-reference resolver | U29-R1, U29-G3 |
| U29-R3 | mosaic-compile: per-backend package-artifact build mode | U29-R1 |
| U29-K-react | mosaic-emit-react: lower `If` / `For` / `HostInput` / `HostButton` / `HostTable` / `HostScroll` | U29-G1, U29-G2, U29-G3 |
| U29-K-swiftui | mosaic-emit-swiftui: same six kernel primitives | same |
| U29-K-qt | mosaic-emit-qt: same six kernel primitives | same |
| U29-K-webcomp | mosaic-emit-webcomponent: pipeline path + same | same |
| U29-K-html | mosaic-emit-html: pipeline path + same | same |
| U29-P1 | First userland package: `mosaic-pkg-grid` (Grid, Cell, Column) | U29-R2, all U29-K-* |
| U29-D1 | Migrate `code/programs/typescript/visicalc` to consume `mosaic-pkg-grid` | U29-P1 |
| U29-X1 | Sweep PR: remove dead Grid/Cell/Column/Input code from each backend | U29-D1 |

**Parallelism:** U29-G1 / U29-G2 / U29-G3 are sequential (each touches
grammar). U29-R1 / U29-R2 are sequential. The U29-K-* family is fully
parallel once grammar is in. U29-P1 fans in from all of them.

---

## 7. Relationship to other specs

- **UI14 moslayout**: §11 (primitive vocabulary) is reframed — the
  vocabulary is now exactly the 15 kernel primitives. Grid, Cell,
  Column, Input become userland.
- **UI24 emit→dispatch**: unchanged. The Flux pattern flows through
  component packages identically.
- **UI25 Input**: the kernel's `HostInput` *is* what UI25 specified,
  including `multiline` (§2.1, #15930: a text area cannot be composed from
  single-line fields, so it stays in the kernel). The rest of the rich
  `Input` (validation, maxLength) is the first candidate after
  `mosaic-pkg-grid` for promotion to a userland package, e.g.
  `mosaic-pkg-input`.
- **UI26 VisiCalc**: the demo migrates per §5.2.
- **UI27 Grid v2**: the sub-part / state-suffix patterns it introduced
  remain valid — they apply to whichever component (kernel or
  userland) declares the sub-parts. Nothing in UI27's mosstyle work is
  invalidated.
- **UI28 Grid v3 Cell-centric**: largely *deprecated* by this spec. The
  Cell-centric decomposition idea is sound; UI28's mistake was placing
  the decomposition logic inside each backend. UI29 keeps the
  decomposition and moves it to a userland package.

---

## 8. Open questions (resolved in implementation PRs)

1. **For-bound shadowing**: does a `For` binding shadow a slot of the
   same name, or is shadowing an error? Spec-level recommendation:
   shadow with a compiler warning.
2. **Else-If chains**: parser-level rewrite to nested `Else { If ... }`?
   Or first-class `Else If` token? Recommendation: parser rewrite, no
   new token.
3. **Static HTML and slot-driven `For`**: the static-HTML backend can't
   render a `For` over a slot whose value is unknown at compile time.
   Recommendation: emit a server-rendered placeholder and document the
   constraint.
4. **Manifest dependency resolution**: lockfile format? Recommendation:
   `mosaic-package.lock` mirroring Cargo's shape.
5. **`HostTable` row/header semantics**: `HostTable` itself probably
   has named slots for `<thead>` / `<tbody>` / `<colgroup>` content.
   Spec the exact slot list in U29-K-react.
6. **Theming across packages**: if `mosaic-pkg-grid` ships a default
   `.dark.msl`, can a host override individual parts? Recommendation:
   yes, via a CSS-style cascade — host's mosstyle wins on collisions
   with the package's defaults.

These are deliberately deferred to keep this spec focused on the
architecture rather than every detail.

---

## 9. What this spec does *not* do

- It does not implement anything. Every entry in §6 is a follow-up PR.
- It does not freeze the kernel forever. The kernel grows by spec
  (UI29-1, UI29-2, ...) but only when a primitive genuinely meets the
  inclusion criteria in §2.2.
- It does not opine on package-registry hosting (npm vs Cargo vs a
  Mosaic-specific registry). That's a separate spec.
- It does not specify the visual / interaction design of any component
  package. `mosaic-pkg-grid` and its peers get their own specs.

The architecture is the contribution. The code follows.
