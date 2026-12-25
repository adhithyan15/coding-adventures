## Unreleased - hardening tests for issue 22609

### Added

- `tests/hardening.test.ts`: limits with work counters, deep specs, typed
  values kept out of messages, unsafe spec text, the injected `pathKind` and
  the Node adapters, frozen built-in flags.

### Changed

- Tests of path-taking behaviour import `api.host.js`. Two assertions that
  expected a typed value in a message now read `value`; one spec with a
  66-character command name raises `maxNameBytes`.
