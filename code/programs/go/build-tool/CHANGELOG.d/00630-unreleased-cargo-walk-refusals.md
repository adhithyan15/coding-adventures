## Unreleased

### Fixed

- Two links to itself in a crate that is no package made the cargo edge walk
  visit `a/b/a/...` until the system gave up. A crate reached through a
  symbolic link is now refused.
- A crate outside the repository had its `Cargo.toml` read and was then left
  out of the cache hash. It now stops the run, absolute path entries included.
- `$CRATE/..` was cleaned away before the unresolved-variable check.
- BUILD files read for cargo commands and declared dependencies must be regular
  files of at most 1 MiB.
- `cargo --path`, `cargo -C` and cargo named by a variable are refused instead
  of read as building nothing.
