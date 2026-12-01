## [Unreleased]

### Changed

- The chain control language recognizes the `proof` role, permits repeated proof-side entries after the signed base, and keeps proof-side suffixes in place when combining a chain with a sign-off. Sign-off and allow-list files refuse `proof`. The loader returns `ProofSideUnsupported` before resolving any chain file until full proof-side loading and gate checks are implemented.
