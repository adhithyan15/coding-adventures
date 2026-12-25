## Unreleased

- Security (CWE-367): `createHostileDom` checked `lieAboutGeometry` and then
  returned the caller's object, whose getters could answer differently, and
  re-read each inner method on every call. It now returns a frozen copy of the
  values checked and takes each method once, when wrapping.
