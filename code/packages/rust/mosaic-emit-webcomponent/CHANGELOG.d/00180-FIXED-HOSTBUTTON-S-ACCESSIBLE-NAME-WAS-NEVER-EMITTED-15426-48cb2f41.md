### Fixed — `HostButton`'s accessible name was never emitted (#15426)

`emit_host_button` never read `a11y-label` and reported no degradation, so
every authored button name was lost on this backend while React, Qt,
SwiftUI, Compose, Flutter and XAML kept it. One helper,
`accessible_name_attr`, now lowers the name for both `HostButton` and
`HostInput`:

- a literal name is escaped when emitted;
- slot, keyword and expression names go through `escapeHtmlAttribute`
  when rendered, since the attribute sits inside `innerHTML`;
- a slot or keyword whose camel form is not a JS identifier is dropped,
  as labels already were;
- `HostInput` also gains the keyword form, and its expression form now
  strips outer parentheses.

Verified in a browser on SegmentedControl's generated element: the
selected option is named "Board, selected". A name of
`x" onfocus="…" autofocus="` stays inside `aria-label`; it adds no
attribute and runs nothing.

