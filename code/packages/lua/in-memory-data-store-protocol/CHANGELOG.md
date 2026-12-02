# Changelog

## Unreleased

- Port `tests/test_protocol.lua` off `busted` onto `coding_adventures.test_bootstrap` (`Harness.Suite`, `Expect.expect`, `Harness.run_main` emitting TAP v14), and update `BUILD` / `BUILD_windows` with `# build-tool: deps=lua/test_bootstrap`.

## 0.1.0 - 2026-07-14

- Add pure-Lua command frames, ASCII command normalization, typed engine
  responses, defensive array copies, and convenience response constructors.
