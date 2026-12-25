## Unreleased

- Security (CWE-460): a `RangeError` from a deep stack during `replaceChildren`,
  `setText` or `remove` could leave the tree half changed. Every tree change now
  prepares its new lists first and commits them with property writes only.
