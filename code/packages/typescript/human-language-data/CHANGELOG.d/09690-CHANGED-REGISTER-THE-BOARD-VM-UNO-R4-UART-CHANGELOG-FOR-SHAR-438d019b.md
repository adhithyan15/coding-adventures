### Changed — register the board-vm-uno-r4-uart changelog for sharding

Split `code/packages/rust/board-vm-uno-r4-uart/CHANGELOG.md` into
`CHANGELOG.d/`, so concurrent changes add separate files. It had one
`## Unreleased` section, so its small-document floor in the test table is zero.
