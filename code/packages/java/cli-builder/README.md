# Java CLI Builder

Native Java implementation of the CLI Builder package.

It validates CLI specs, parses argv according to the repo's JSON schema, and
returns one of three outcomes:

- `ParseResult`
- `HelpResult`
- `VersionResult`

The package also exposes `CliBuilder.validateSpec(...)` helpers for validating
spec files outside the parse path.

## Dependencies

Specs are read with the in-repo [`json-value`](../json-value) package (and its
`json-parser`/`json-lexer` chain), consumed as Gradle composite builds. There is
no third-party runtime dependency; Jackson is no longer used. See the
[changelog](CHANGELOG.md) for the few documented input differences.
