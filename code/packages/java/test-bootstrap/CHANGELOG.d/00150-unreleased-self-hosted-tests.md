## [Unreleased]

### Changed

- **Self-hosted unit tests (JUnit removed):** the package's own 263 unit tests
  now run on its own L0 runner instead of JUnit 5. `SelfTest` (test sources)
  registers every former `@Test` method as a case with id `Class.method` on one
  `Suite` and exits through `L0Runner.runMain`; the `junit-jupiter`,
  `junit-platform-launcher` dependencies and `useJUnitPlatform()` are gone, and
  there is no dependency on the published `test-bootstrap` coordinate (the test
  source set sees the main classes). `build.gradle.kts` gains the `runTests`
  `JavaExec`, `tasks.test { enabled = false; dependsOn(runTests) }` and JaCoCo
  applied to `runTests` (0.95 LINE gate kept). Assertions are kept one for one
  through a small JUnit-compatible `support.Assertions` shim that does not use
  `Expect`.
- **Circularity guard:** `SelfTest` verifies, independently of the runner's own
  verdict plumbing, that a built-in canary (a nested suite with a deliberately
  failing and a panicking case) is reported as `not ok` with exit status 1, and
  that the registered case count equals the TAP plan and the number of `ok`
  lines. It exits non-zero (3 for the canary, 4 for the count) otherwise. The
  `SelfCorpusRunner` / `warrant_negctl.py` / conformance steps in `BUILD` are
  unchanged. The published version stays 0.5.0.
