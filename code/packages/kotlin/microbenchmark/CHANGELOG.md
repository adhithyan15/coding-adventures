# Changelog

## [Unreleased]

- Read and write reports without `jackson-databind`: reports are parsed with the in-repo `java/json-value` package and written by a small local writer, and the `implementation` dependency on Jackson (`com.fasterxml.jackson.core:jackson-databind:2.18.3`) is removed from the published artifact. The new runtime dependency is `com.codingadventures:json-value:0.1.0` (publish it, with its parser chain, before this package). Public API unchanged; `settings.gradle.kts`, `BUILD` and `BUILD_windows` now include the json-value chain (`BUILD` takes the shared `jvm-test-bootstrap` lock because included builds write to shared build directories).
- Report output is byte-for-byte unchanged: the writer reproduces Jackson's `DefaultPrettyPrinter` layout (`"key" : value`, one-line arrays such as `[ 1, 2 ]` and `[ ]`, `Double.toString` numbers with upper-case `E`, `"NaN"`/`"Infinity"` quoted, upper-case `\u001F` escapes, no escaping of `/`, DEL or non-ASCII). It was compared against the previous writer on 20,000 random reports. json-serializer's layout differs in all of these, which is why it is not used for output.
- Replay counts values with a linear, string-aware pre-scan before parsing and refuses documents over the 65,536-node budget with "report exceeds the JSON value limit". json-value's grammar parser needs far more memory per value than Jackson's tree, so without the pre-scan a 4 MB `[1,1,...]` (two million elements) exhausted the heap; it is now refused in milliseconds (negative-control test `refusesTooManyValuesBeforeParsingNegativeControl`). Escaped keys in the duplicate-key check are decoded inline.
- The same pre-scan also bounds tokens (each string, each structural character, each run of other non-space characters) at five per budgeted value. Without it, text that is not valid JSON but dense in tokens (four million commas, `1 1 1 ...`, `"a""a"...`) counted as almost no values and reached json-value's lexer, which built every token before rejecting the text and could exhaust a small heap. Such input is now refused at once with "report exceeds the JSON value limit", pinned by `refusesTokenDenseInvalidTextBeforeLexingNegativeControl`.
- Report input is accepted and rejected exactly as before for 30,000 generated valid, mutated and edge-case reports: duplicate keys are still rejected at any depth (json-value alone keeps the last value, so a small scan of the text rejects them first, including keys spelled with escapes), depth is still limited to 128, text after the document is still rejected, and the 4 MiB text, 65,536-node and exact signed 64-bit integer limits are unchanged. Remaining differences are limited to the wording of the `IllegalArgumentException` message for malformed JSON ("invalid JSON report" now also covers an empty document, which used to say "report must be an object"), number literals of 1,001 to 4,300 characters being parsed rather than refused by the reader (they are still refused by the schema checks), and replay of a very large report being slower (about 0.4 s for a 10,000-pair, 0.9 MB report, versus about 0.04 s).
- Tests: add `ReportCodecFormatTest`, which pins the exact output bytes against text produced by the previous Jackson writer and covers the duplicate-key scan.
- Migrate the tests off JUnit 5 / `kotlin.test` and Jackson onto `kotlin/test-bootstrap` TAP v14 with a test-private
  `Check.kt`, `Node.kt` (over the in-repo `java/json-value` package) and `JsonText.kt`; the report tamper tests now edit a
  decoded plain map/list tree instead of Jackson `ObjectNode`s. Every case and assertion is preserved and the
  95% JaCoCo instruction gate is kept on the `runTests` task. `BUILD` and `BUILD_windows` declare `# build-tool: deps=`
  and `BUILD` takes the shared `jvm-test-bootstrap` lock.

## 0.1.0

- Add paired collection, portable analysis, report replay, and indexed-array CLI.
- Accept generic workload labels containing a non-NUL character outside ASCII whitespace; retain U+2003 and other Unicode whitespace during replay.
- Run the installed-jar consumer and 40-pair report replay through a POSIX helper from `BUILD`, while keeping the PowerShell helper for `BUILD_windows`.
- Declare the clock, replay-file, and standard-stream capabilities; enforce benchmark pair and replay-input bounds before analysis.
- Reject NUL in all metadata strings and invocation arguments while retaining empty argument strings.
- Configure `kotlin.compiler.execution.strategy=in-process` and `kotlin.incremental=false` in `gradle.properties` so Kotlin Gradle Plugin 2.1.20 does not leave a background compile daemon holding output pipes open on Windows.
