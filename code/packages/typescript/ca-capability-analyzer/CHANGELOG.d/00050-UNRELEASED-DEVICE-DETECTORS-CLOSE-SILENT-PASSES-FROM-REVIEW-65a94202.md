## [Unreleased] - Device detectors: close silent passes from review (#24092)

### Fixed
- A local `export { navigator as nav }` (also `localStorage`, `Notification`)
  and `export * from "child_process"` are reported.
- A file that cannot be parsed or walked gives an UNRESOLVED device finding
  instead of none. So do `eval`, `new Function`, `Function(..)` and timers
  given text.
- `child_process` is followed through `import x = require(..)`, assignment and
  `.then` parameters, with an UNRESOLVED backstop for unattributed spawn calls.
  Unreadable or spread spawn options are UNRESOLVED.
- `top`, `parent`, `frames`, `opener` and `content` are global roots.
- `window` and `navigator` are hidden only by a parameter of a clearly
  different type. Media elements looked up in the document count for `.play()`.
- Evidence is escaped and capped. `--json` adds `passed` and `enforcedPassed`.
