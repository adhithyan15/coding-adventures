# Kotlin CLI Builder

Native Kotlin implementation of the CLI Builder package.

It loads and validates CLI Builder JSON specs, parses argv, and returns one of:

- `ParseResult`
- `HelpResult`
- `VersionResult`

Validation helpers are also exposed through `CliBuilder.validateSpec(...)`.

## Dependencies

Specs are read with the in-repo [`java/json-value`](../../java/json-value)
package (and its `json-parser`/`json-lexer` chain), consumed as Gradle composite
builds. There is no third-party runtime dependency; Jackson is no longer used.
See the [changelog](CHANGELOG.md) for the few documented input differences.
