## [Unreleased] - Device detectors fail closed on unproven values (#24092)

### Fixed
- `child_process` arguments and options must be inline literals; any name,
  spread, computed key, `__proto__` or enabling `shell` is UNRESOLVED.
- Computed members and unbound loads of `child_process`, value uses of
  `Function`, `.constructor(text)`, timers without a provable function, and
  loaders made by `createRequire` are UNRESOLVED.
- Reading type annotations is indexed, remembered and capped (a 155 KB file
  took about two minutes).
- `frames[0]` stays on the global; elements from list lookups count for
  `.play()`.
