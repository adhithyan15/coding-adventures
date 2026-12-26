### Changed — register the vm-core and jit-core changelogs for sharding

Split `code/packages/rust/vm-core/CHANGELOG.md` and
`code/packages/rust/jit-core/CHANGELOG.md` into `CHANGELOG.d/`, so concurrent
changes add separate files (issues 22826 and 22868).
