## 0.1.0 - 2026-12-26

### Added

- Events (BR05 slice 3): listeners with `capture`, `once`, `passive` and
  `signal`; capture, target and bubble dispatch over a path taken before any
  listener runs; `on…` handlers; the eight event classes.
- Default actions for checkbox, radio, `label`, submit and reset, with
  `checked`, `defaultChecked` and `form.reset()`.
- Focus (`focus`, `blur`, `activeElement`, `tabIndex`) and `resetDocument`.
- The window's `addEventListener`, `removeEventListener` and `dispatchEvent`,
  returned by `createDomEnvironment`, and an injectable `reportError`.
- Budgets `maxListenersPerTarget`, `maxListeners` (per tree),
  `maxDispatchDepth`, `maxDispatchesPerTask` and `maxWorkPerTask` (CWE-400,
  CWE-407, CWE-674, CWE-770, CWE-835).

### Fixed

- Attribute names and values are read from private fields, so an `Attr` given
  its own `value` can no longer misreport the byte count of a tree (CWE-693).
