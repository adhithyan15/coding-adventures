## Unreleased

- Fix (CWE-178): selectors lower-cased the attribute name they asked for but
  the recording DOM stored names as written, so `[viewBox]` never matched.
  Attribute names are now ASCII case-insensitive and stored lower-cased, as on
  HTML elements in a browser. `get`, `set`, `has`, `remove`, `outline` and the
  name given to `attributeChanged` follow. As in a browser, an
  `observedAttributes` entry with upper case never fires.
