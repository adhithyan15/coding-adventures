## [Unreleased] - Device detectors: importer results and namespaces (#24092)

### Fixed
- A literal `import_module` / `__import__` call used directly reads as the
  module it names; `posix` and `subprocess.os` read as `os`.
- `__dict__`, `vars()` and computed `getattr` on a process, device or loaded
  module are UNRESOLVED, as is a loaded process module passed around.
- Star imports of unrelated modules are not remembered, which ended a
  quadratic path.
