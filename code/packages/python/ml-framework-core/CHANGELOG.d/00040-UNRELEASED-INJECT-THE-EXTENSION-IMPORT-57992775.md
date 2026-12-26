## Unreleased — inject the extension import

### Changed

- `_rust_backend.load_rust_extension()` takes the importer as a parameter; tests pass a failing or a fake one instead of reloading the module with a patched `sys.modules` (CI-S16, #22857).

