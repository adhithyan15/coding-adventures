# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Port `tests/test_http_core.lua` off `busted` onto `coding_adventures.test_bootstrap` (`Harness.Suite`, `Expect.expect`, `Harness.run_main` emitting TAP v14), and update `BUILD` / `BUILD_windows` with `# build-tool: deps=lua/test_bootstrap`.

## [0.1.0] - 2026-04-18

### Added

- Implemented shared `Header`, `HttpVersion`, `BodyKind`, `RequestHead`, and `ResponseHead` types
- Added helper functions for case-insensitive header lookup plus `Content-Length` and `Content-Type`
- Added unit tests covering version parsing, header lookup, content helpers, and semantic head helpers

### Fixed

- Pinned the rockspec source to an immutable HTTPS git ref for reproducible installs
- Installed the package before running tests and set `LUA_PATH` so `busted` can load the module in CI
