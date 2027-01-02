## [Unreleased] - sharded changelog scaffolding

### Changed

- New packages get `CHANGELOG.d/_meta.md` plus a first ranked shard instead of
  a monolithic `CHANGELOG.md` (CI-S20, #22916). The generated gemspec and cabal
  file list `CHANGELOG.d/*.md`.
