# Changelog

## [Unreleased]

- Migrate the tests off JUnit 5 / `kotlin.test` and Jackson onto `kotlin/test-bootstrap` TAP v14 with a test-private
  `Check.kt`, `Node.kt` (over the in-repo `java/json-value` package) and `JsonText.kt`; the report tamper tests now edit a
  decoded plain map/list tree instead of Jackson `ObjectNode`s. Every case and assertion is preserved and the
  95% JaCoCo instruction gate is kept on the `runTests` task. Jackson remains an `implementation` dependency of the
  shipped `ReportCodec`; only the tests stopped using it. `BUILD` and `BUILD_windows` declare `# build-tool: deps=`
  and `BUILD` takes the shared `jvm-test-bootstrap` lock.

## 0.1.0

- Add paired collection, portable analysis, report replay, and indexed-array CLI.
- Accept generic workload labels containing a non-NUL character outside ASCII whitespace; retain U+2003 and other Unicode whitespace during replay.
- Run the installed-jar consumer and 40-pair report replay through a POSIX helper from `BUILD`, while keeping the PowerShell helper for `BUILD_windows`.
- Declare the clock, replay-file, and standard-stream capabilities; enforce benchmark pair and replay-input bounds before analysis.
- Reject NUL in all metadata strings and invocation arguments while retaining empty argument strings.
- Configure `kotlin.compiler.execution.strategy=in-process` and `kotlin.incremental=false` in `gradle.properties` so Kotlin Gradle Plugin 2.1.20 does not leave a background compile daemon holding output pipes open on Windows.
