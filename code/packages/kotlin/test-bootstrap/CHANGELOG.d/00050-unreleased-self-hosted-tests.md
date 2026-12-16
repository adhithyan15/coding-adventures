## [Unreleased]

### Changed

- **Self-hosted unit tests (B06a wave (c)):** the package's own 116 unit tests
  no longer use JUnit 5 / `kotlin.test`. They run on the package's own L0
  runner via `src/test/kotlin/.../SelfTest.kt` (one `Suite`, case ids
  `<Class>/<method>`), launched by a new `runTests` `JavaExec` task;
  `tasks.test` is disabled and depends on it, and JaCoCo (same 95% LINE gate,
  97.8% before and after) is attached to `runTests`. Removed `kotlin("test")`,
  `junit-jupiter`, `junit-platform-launcher` and `useJUnitPlatform()`.
- Added test-only plain assertion helpers (`testkit/Assertions.kt`) with the
  same contracts as the kotlin.test functions they replace.
- **Circularity guard:** `SelfTest` independently verifies, before exiting 0,
  that registered == executed == reported case counts and that a built-in
  canary suite with deliberately failing cases is reported as failing
  (exit code 3 otherwise). `BUILD` still runs `SelfCorpusRunner`,
  `warrant_negctl.py --sabotage always-pass` and
  `bootstrap_harness_conformance.py` unchanged. Version stays 0.2.0.
