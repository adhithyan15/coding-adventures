## [Unreleased] - Device detectors: exported loads and indirect calls (#24092)

### Fixed
- An exported declaration or `export import` that binds `child_process` is
  UNRESOLVED at the exporting file.
- `.call`, `.apply` and `.bind` on loaders and constructors, and
  `createRequire` taken other than by import, are UNRESOLVED.
- Member chains are not walked in a file that never loads `child_process`.
- So is a load assigned later to an exported `let` or `var`.
