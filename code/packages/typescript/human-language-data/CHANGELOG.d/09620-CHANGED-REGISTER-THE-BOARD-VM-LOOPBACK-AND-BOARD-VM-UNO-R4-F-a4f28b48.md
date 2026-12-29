### Changed — register the board-vm-loopback and board-vm-uno-r4-firmware changelogs for sharding

Split `code/packages/rust/board-vm-loopback/CHANGELOG.md` and
`code/packages/rust/board-vm-uno-r4-firmware/CHANGELOG.md` into `CHANGELOG.d/`,
so concurrent changes add separate files. Each had one `## Unreleased` section,
so each has a small-document floor of zero in the test table.
