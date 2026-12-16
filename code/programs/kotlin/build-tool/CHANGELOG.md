# Changelog

## Unreleased

- Move the tests off jackson-databind and JUnit 5 onto the in-repo
  `test-bootstrap` L0 harness and `java/json-value`, consumed as Gradle
  composite builds, so rebuilds no longer download test dependencies from
  Maven Central (which rate-limited unrelated PRs with HTTP 429). The same
  three cases and assertions run as a `runTests` JavaExec task; the JaCoCo
  agent is attached to it and the 95% line-coverage gate is unchanged. BUILD
  and BUILD_windows now declare the in-repo dependencies and share the
  `jvm-test-bootstrap` lock.

- Pin Kotlin compiler execution to in-process, non-incremental mode in the
  package-local Gradle properties so package builds and CI use the same
  settings. The Kotlin Gradle Plugin reads these as project properties, not
  JVM `-D` system properties.

- Skip `package-metadata-selection-*.json` cases, whose options carry
  `metadata_policy: "package_local"`. That variant keeps edits to a
  package's root changelog, capability manifest and assurance evidence from
  reaching its dependents; this core does not model the policy, so it skips
  the variant exactly as it skips `trigger_relations` and still replays the
  unchanged twelve-case legacy diff roster. The skip covers all seven
  variant cases, including the platform BUILD-front and disallowed-type cases.

- Consume all 19 shared graph/diff fixtures, including empty and partial-cycle
  graphs, portable character-class globs, known near-BUILD paths, and exact
  recursive BUILD-front recognition.

## 0.1.0 - 2026-09-19

- Add an independent process-free native graph and diff-selection core.
- Consume all 14 shared graph/diff fixtures directly through Kotlin/JUnit.
- Enforce deterministic graph output, Unicode-scalar work limits, portable
  glob behavior, repository-boundary digest validation, and stable errors.
- Add warnings-as-errors compilation and a 95% JaCoCo line-coverage gate.
