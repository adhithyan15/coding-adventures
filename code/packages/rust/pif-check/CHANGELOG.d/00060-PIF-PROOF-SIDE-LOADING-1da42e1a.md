## [Unreleased]

### Added

- The loader now reads repeated unsigned proof-side files in chain order, enforces imports from every preceding file, folds them into the full environment digest, and leaves the signed-base digest unchanged. It refuses proof-side axioms and goal records, checks claim goal constants against declarations from every proof-side and claim file even without a goals list, and applies axiom registry matching to the exact ordered prefix before each claim file. Reports include each proof-side file digest.
