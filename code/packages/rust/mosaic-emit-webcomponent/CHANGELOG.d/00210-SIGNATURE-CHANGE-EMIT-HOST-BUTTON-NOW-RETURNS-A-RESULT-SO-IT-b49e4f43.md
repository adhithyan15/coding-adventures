- **Signature change:** `emit_host_button` now returns a `Result` so it can
  report these errors.

Checked in Node: the emitted template for a three-option `For` was evaluated
with `selectedIndex` 0, 2, `"2"` and -1, and every state was `true` or
`false`, as expected.

### Fixed — list story fixtures render as JS arrays in the slot table (#15428)

`js_literal_for_fixture` turns a list fixture into an escaped array literal
for the slot table's `fallback:`. A shape that does not match the slot keeps
the generated `[]`.

### Fixed — `HostButton`'s accessible name was never emitted (#15426)

`emit_host_button` never read `a11y-label` and reported no degradation, so
every authored button name was lost on this backend while React, Qt,
SwiftUI, Compose, Flutter and XAML kept it. One helper,
`accessible_name_attr`, now lowers the name for both `HostButton` and
`HostInput`:

