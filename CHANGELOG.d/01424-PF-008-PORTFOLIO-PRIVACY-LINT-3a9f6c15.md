### Added

- **PF-008: portfolio privacy lint.**

Adds `code/scripts/portfolio_privacy_lint.py`, which scans files and
directories of published content and refuses absolute home paths (macOS,
Linux, Windows), e-mail addresses (allowing `noreply@anthropic.com` and
`example.com`/`example.org`), terms from an optional private wordlist named by
`PORTFOLIO_PRIVATE_WORDLIST` (never committed, never echoed in output, fail
closed when unreadable), and a built-in whole-word deny list of benchmark
markers that must not be published. Skips binary, oversized and symlinked
files. Tests: 23, 99% coverage; run in the `contracts` CI job.
