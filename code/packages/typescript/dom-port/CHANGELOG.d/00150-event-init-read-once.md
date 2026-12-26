## Unreleased

- Security (CWE-367, CWE-20): `dispatch` re-read the caller's `init` for every
  node of the path, so a getter ran once per node and could answer differently
  each time, and values of any type reached listeners. Each field is now read
  once, type-checked and defaulted before the target is resolved. `null` is no
  longer accepted where a boolean, string or number is expected.
