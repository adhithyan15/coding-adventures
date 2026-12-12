## [Unreleased]

### Added

- The loader applies one gate-owned aggregate byte allowance to unsigned proof-side and claim
  files, excluding signed base files. The default matches the prior 64 MiB single-file claim
  allowance; gate options may lower it. Proof-side loading remains guarded in this preparation
  slice.
