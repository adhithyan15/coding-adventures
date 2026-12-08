# Changelog

## Unreleased

- Add retryable callback execution for WAL retirement plans, preserving ordered attempts and directory-sync outcomes.
- Add distinct cold-cleanup execution that composes exact observed names internally, including obsolete aliases and zero-number WAL basenames.
