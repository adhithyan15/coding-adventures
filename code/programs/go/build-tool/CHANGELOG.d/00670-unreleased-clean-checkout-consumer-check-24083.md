## [Unreleased] - clean-checkout consumer check (#24083 part 2)

### Added

- `-clean-consumers` (CI-S26): finds TypeScript packages whose entry points or
  file layout changed since `-diff-base`, and runs their consumers' BUILDs, each
  after `git clean -ffdx` of the TypeScript package directories, so one BUILD's
  `dist/` cannot satisfy another. With `-consumer-all`,
  `-consumer-sample-seed`, `-consumer-cap`, `-consumer-budget-seconds`,
  `-consumer-shard`, `-consumer-baseline-root` and `-consumer-report`.
  `-dry-run` selects without touching the tree. Exit 1 is a new failure, 2 is
  undecided.
- `internal/entrychange`, the pure trigger detector.
- `internal/cleanconsumers`, selection, sampling, the runner, the git cleaner
  and the report.
- `executor.RunPackage`, one package's BUILD with no cache or dependencies.
