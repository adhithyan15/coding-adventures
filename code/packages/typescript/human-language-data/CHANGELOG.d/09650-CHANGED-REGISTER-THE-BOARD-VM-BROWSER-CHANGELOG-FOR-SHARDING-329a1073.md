### Changed — register the board-vm-browser changelog for sharding

Split `code/packages/rust/board-vm-browser/CHANGELOG.md` into `CHANGELOG.d/`,
so concurrent changes add separate files. It had one `## Unreleased`
section, so its small-document floor in the test table is zero.
