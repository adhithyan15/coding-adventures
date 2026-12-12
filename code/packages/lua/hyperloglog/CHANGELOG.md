# Changelog

## Unreleased

- Port `tests/test_hyperloglog.lua` off `busted` onto `coding_adventures.test_bootstrap` (`Harness.Suite`, `Expect.expect`, `Harness.run_main` emitting TAP v14), and update `BUILD`, `BUILD_windows`, and `README.md` with `# build-tool: deps=lua/test_bootstrap`.

## 0.1.0 - 2026-07-15

- Add a pure Lua HyperLogLog cardinality estimator.
- Support deterministic hashing, bounded precision, merging, clearing, and
  estimator metadata.
- Add Busted coverage, LuaRocks metadata, build scripts, and a capability
  declaration.
