## Unreleased

- Security (CWE-79): `set` and `animate*` elements accepted a script URL in
  `to`, `from`, `by` or `values`, which SVG copies into `href`. These are now
  refused on those elements. New exports `ANIMATION_ELEMENTS` and
  `ANIMATION_VALUE_ATTRIBUTES`.
