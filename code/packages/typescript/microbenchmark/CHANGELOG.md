# Changelog

- Tests run on Node's built-in test runner through
  `@coding-adventures/test-bootstrap`; `vitest` and `@vitest/coverage-v8` are
  gone. Coverage is gated at 95% of lines and of branches (it was about 90% and
  84%, gated at 80% of lines). New tests run the command from source and cover
  the refusals of `collect`, `analyze` and `replayReport` (22 tests, up from 14).
- BUILD and BUILD_windows install and build test-bootstrap before
  rank-statistics, which now has a `file:` devDependency on it after its
  Vitest exit. Standalone builds need it, and the BUILD validator requires the
  reference.
- Reject duplicate decoded JSON object members during raw replay and reject
  unknown top-level report members while retaining the object-based API.
- Reject more than 10,000 pairs in public analysis before mapping pair fields.
- Reject inherited Object member names as CLI options; only explicitly
  declared flags may update benchmark configuration.
- Validate the complete optional metadata group, descriptive/profile strings,
  and invocation strings before projecting core report replay.
- Fall through empty ambient revision labels using the existing GIT_REVISION,
  GITHUB_SHA, unknown precedence; validate produced reports before output.

## 0.1.0

- Add paired observation analysis, deterministic collection, report replay, and indexed-array driver.
- Preserve signed-64-bit integer values through lossless JSON and BigInt collection.
