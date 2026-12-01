# Changelog

## Unreleased

- Exposed raw checkpoint fragment assembly so version-aware callers can reuse the exact physical admission checks.
- Added canonical FTLC page fragmentation and ordered reassembly with erased padding, per-fragment commit markers, and complete-frame validation.
