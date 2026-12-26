- `HostInput` also gains the keyword form, and its expression form now
  strips outer parentheses.

Verified in a browser on SegmentedControl's generated element: the
selected option is named "Board, selected". A name of
`x" onfocus="…" autofocus="` stays inside `aria-label`; it adds no
attribute and runs nothing.

### Changed — `HostScroll` honours its axis, and no longer scrolls both ways (UI61, #14854)

Same deliberate narrowing as the html backend.

### Fixed — a doubled separator in merged inline styles (#14826)

Every styled `Row` and `Column` emitted `flex-direction: row;; gap: 8px`.
`merge_styles` joins with `"; "`, and some built-in styles already end in `;`
(`"flex-direction: row;"`) while others do not (`"flex: 1"`), so the join
doubled up on exactly the ones that did.

Only the **join** is normalised — a built-in emitted on its own keeps its
trailing `;` unchanged, which is what the existing output tests pin.

Harmless to CSS parsers, but it is malformed output that a person reads, and it
appeared in every flex container the backend emits.

Worth noting how it survived: `row_builtin_style_merges_with_part_style`
asserted the literal `"flex-direction: row;; height: 24px"` — the defect was
**pinned by a test**, written from observed output rather than from the claim
the test makes, which is about *order* (built-in first, so the author wins a
collision). That claim is unchanged; the assertion now also rejects `;;`
outright, so the whole class is covered rather than this one property.

### Added — `HostInput.disabled` (#14786)

`HostInput` had `read-only` but no way to say *unavailable*. `disabled` now
lowers to the boolean HTML attribute, emitted only when the bound slot is
true, and stays separate from `readonly`.

Spec: `code/specs/UI58-hostinput-disabled.md` (#14786). Landed on all eight
backends in one change — a partly-landed prop would make a disabled input
*less* restricted on whichever backend lagged.

### Added - native browser HostSlider

Web Component templates now lower `HostSlider` to `<input type="range">` with
literal and slot-backed range values, disabled/accessibility bindings,
continuous `input` dispatch, and committed `change` dispatch.

### Fixed - lower compatibility Input nodes

Web Component templates now lower the legacy `Input` surface, including its
multiline textarea shape and existing value, placeholder, length, read-only,
and event bindings.

### Added - activate UI49 slot-owned style states (#14312)

Generated Custom Elements now apply mosstyle states owned by `one-of` slots
through attribute-backed runtime CSS conditionals. Multiple enum axes follow
model slot declaration order, while existing `state-when-*` structural and
interaction layers retain higher precedence. The shared part-style path covers
generic nodes and specialized host primitives.

### Fixed - preserve HostInput accessible names (#13717)

Web Component templates now retain literal, slot-backed, and expression-backed
`HostInput.a11y-label` values as escaped `aria-label` attributes.

### Security - validate literal HostLink.href scheme; upgrade safeHref to an allowlist (#13052)

Follow-up to #12038 (the identical XAML gap). A literal `href` was spliced
into a real `<a href="...">` with only HTML-attribute escaping — no scheme
check — while the slot-bound path already routed through a `safeHref`
runtime helper, but that helper only blocklisted three schemes
(`javascript`/`data`/`vbscript`), missing custom protocol handlers and any
future dangerous scheme.

Two changes: (1) a new `has_disallowed_uri_scheme` Rust function rejects a
literal `href` at compile time (new `PipelineEmitError::UnsafeUriScheme`
variant) when it carries an explicit, disallowed scheme — a relative
reference with no scheme at all (`"#"`, `"/about"`) is unaffected, since
that's the common in-app-routing shape. (2) `safeHref` itself is upgraded
from the 3-item blocklist to the same allowlist (`http`/`https`/`mailto`),
so a literal and a slot-bound href of the same value now get the same
verdict.

Checked unconditionally (not gated on `external: false`), unlike the
native-widget backends (Qt/XAML/Compose/SwiftUI/Flutter): the `href`
attribute here lands on a real `<a>` element reachable outside the
`onclick` handler (middle-click, "open in new tab", drag) even when
`external: false`'s `event.preventDefault()` blocks the ordinary click
path.

### Fixed - host-controlled shadow-DOM interpolation

Generated pipeline components now encode dynamic text and quoted-attribute
values before assigning their template to `shadowRoot.innerHTML`. Dynamic link
targets reject executable `javascript:`, `data:`, and `vbscript:` schemes, and
runtime column widths are constrained to finite numbers. Host props and loop
items can no longer escape their intended text, attribute, URL, or numeric CSS
contexts.

### Fixed - project-shell named node-slot mounting

Generated Web Component shells now recognize `node` and component props from
`window.mosaicHost`, attach host-provided `Element` values to the component's
light DOM with the declared `slot` name, and replace only the prior host-owned
element on refresh. `HostSurface` named slots can now receive real content in a
runnable shell instead of a stringified attribute.

### Added - host-owned surface composition

`HostSurface ( content: slot: ... )` now lowers through the platform-native
named-slot mechanism, preserving the Mosaic-styled shadow-DOM container.

### Added — UI32-K-webcomp — `--emit-project` standalone-HTML shell

L4 of UI32 ([spec PR #4286](https://github.com/adhithyan15/coding-adventures/pull/4286); L2 React #4297, L3 HTML #4309). `mosaic-compile --backend webcomponent --emit-project` now produces an `index.html` shell alongside the component `.js`:

