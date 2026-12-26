## [Unreleased] - nightly sweep (image-oracle)

### Added

- PAM with grey or RGB plus alpha at any maxval up to 65535, as
  `pngtopam -alphapam` writes it, scaled to eight bits.
- `check_case`, the checks of one case; `check_corpus` uses it.
- `RunLimits::max_prefixes`, which caps relation M7 on large files.
- Exact tolerance for PNG.
