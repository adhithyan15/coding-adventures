# Changelog — @coding-adventures/cli-builder

All notable changes to this package are documented here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/).
Versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## Unreleased

- `BUILD` no longer installs `test-bootstrap`: `directed-graph` stopped
  naming it as a dev dependency, so it is no longer a prerequisite and the
  build tool rejected the reference as undeclared. The README setup steps
  no longer install it either.

- Add a source-checkout walkthrough using the real TypeScript `head` and `wc`
  consumers, with the JSON contract, setup commands, generated help, successful
  output, invalid-flag diagnostic and recorded exit statuses.

## [1.1.0] — 2026-03-22

### Added

- **Count type** (`type: "count"`) — New flag type that consumes no value token.
  Each occurrence increments an integer counter starting from 0. In stacked
  short flags, each character increments independently: `-vvv` = 3,
  `--verbose --verbose` = 2. Default is 0 when the flag is absent.

- **Enum optional values** (`default_when_present`) — New field on enum flag
  definitions. When an enum flag has this field and appears without a value
  (e.g., `--color` instead of `--color=always`), the `default_when_present`
  value is used. Disambiguation: if the next token is a valid enum member,
  it is consumed as the value; otherwise `default_when_present` is used.
  Validated at spec load time: must be of type "enum" and the value must be
  a member of `enum_values`.

- **Flag presence detection** (`explicitFlags`) — New `explicitFlags: string[]`
  field on `ParseResult`. Every time a flag token is consumed from argv, the
  flag's ID is appended to this array. Lets callers distinguish "user set
  --color=auto" from "color defaulted to auto". Flags that appear multiple
  times (e.g., `-vvv`) appear multiple times in the array.

- **int64 range validation** — Integer parsing now rejects values outside
  `Number.MIN_SAFE_INTEGER` to `Number.MAX_SAFE_INTEGER` (-(2^53-1) to
  2^53-1) with an `invalid_value` error. JavaScript's Number type silently
  loses precision beyond this range, making this a correctness hazard for
  IDs, timestamps, and large counters.

### Changed

- `ValueType` union now includes `"count"` alongside `"boolean"`, `"string"`,
  etc.

- `FlagDef` interface gains optional `defaultWhenPresent?: string` field.

- `ParseResult` interface gains `explicitFlags: string[]` field.

- Help generator shows `[=VALUE]` for enum flags with `default_when_present`
  (instead of `<VALUE>`) to indicate the value is optional.

- Count flags display like boolean flags in help text (no value placeholder).

---

## [0.3.0] — 2026-03-22

### Added

- **`validateSpec()`** — standalone function that validates a CLI Builder JSON
  spec file at a given path and returns a `ValidationResult` (with `valid` boolean
  and `errors` string array) instead of throwing exceptions. Useful for editor
  tooling, CI pipelines, and programmatic checks.

- **`validateSpecObject()`** — same validation but accepts an already-parsed
  plain object instead of a file path. No I/O required.

- **`ValidationResult`** interface — the return type for both validation
  functions: `{ valid: boolean; errors: string[] }`.

---

## [0.2.0] — 2026-03-22

### Changed

- Arguments now use `display_name` instead of `name` for the display label in help text.
  Both fields are accepted for backward compatibility — `display_name` is preferred, with
  `name` as a fallback. In the `ArgDef` interface, the field is renamed from `name` to
  `display_name`.

## [0.1.0] — 2026-03-21

### Added

- **`SpecLoader`** — reads and validates CLI Builder JSON spec files (v1.0).
  Validates all required fields, cross-references (conflicts_with, requires,
  mutually_exclusive_groups), enum values, variadic argument counts. Builds
  the flag dependency graph (G_flag) using `@coding-adventures/directed-graph`
  and calls `hasCycle()` to reject circular `requires` dependencies.

- **`TokenClassifier`** — classifies argv tokens into typed events:
  `END_OF_FLAGS`, `LONG_FLAG`, `LONG_FLAG_WITH_VALUE`, `SINGLE_DASH_LONG`,
  `SHORT_FLAG`, `SHORT_FLAG_WITH_VALUE`, `STACKED_FLAGS`, `POSITIONAL`,
  `UNKNOWN_FLAG`. Implements longest-match-first disambiguation for
  `single_dash_long` flags (e.g., `-classpath` is never decomposed as stacked
  short flags when declared as a single-dash-long flag).

- **`PositionalResolver`** — implements §6.4.1 partitioning algorithm: assigns
  a flat list of positional tokens to named argument slots. Handles the
  "last-wins" pattern for variadic arguments with required trailing arguments
  (the `cp SOURCE... DEST` pattern).

- **`FlagValidator`** — validates §6.4.2 flag constraints after scanning:
  `conflicts_with` (bilateral pairwise), `requires` (transitive via G_flag
  using `transitiveClosure`), `required` flags with `required_unless` exemption,
  and `mutually_exclusive_groups` (both violation and missing required group).

- **`HelpGenerator`** — auto-generates formatted help text from the spec.
  Supports root help and scoped subcommand help. Sections: USAGE, DESCRIPTION,
  COMMANDS, OPTIONS, ARGUMENTS, GLOBAL OPTIONS. Formats flag signatures with
  value names, appends `[default: X]` for flags with defaults.

- **`Parser`** — the main entry point. Implements the three-phase algorithm:
  Phase 1 (routing via command graph traversal), Phase 2 (scanning via
  `ModalStateMachine` from `@coding-adventures/state-machine`), Phase 3
  (validation). Returns `ParseResult`, `HelpResult`, or `VersionResult`.
  Collects all errors and throws `ParseErrors` on failure.

- **Error hierarchy**: `CliBuilderError` → `SpecError` (fatal load-time) and
  `ParseErrors` (runtime, holds `ParseError[]` for multi-error reporting).

- **Type system** (`types.ts`): `CliSpec`, `CommandDef`, `FlagDef`, `ArgDef`,
  `ExclusiveGroup`, `ParseResult`, `HelpResult`, `VersionResult`, `ParserResult`,
  `ValueType`, `ParsingMode`.

- **All four parsing modes** implemented:
  - `gnu` (default): flags anywhere, `--` ends flag scanning
  - `posix`: first non-flag positional ends flag scanning
  - `subcommand_first`: first non-flag token is always a subcommand
  - `traditional`: first token without `-` treated as stacked flag chars (tar-style)

- **Type coercion**: integer and float values coerced at parse time, not returned
  as raw strings. Enum values validated against `enum_values`.

- **Fuzzy matching**: `unknown_command` and `unknown_flag` errors include a
  `suggestion` field when a valid token has Levenshtein distance ≤ 2.

- **Repeatable flags**: flags marked `repeatable: true` accumulate into arrays.
  Non-repeatable flags produce a `duplicate_flag` error on second occurrence.

- **Test suite**: 90%+ coverage target. Four test files covering SpecLoader,
  TokenClassifier, HelpGenerator, and Parser integration tests using embedded
  JSON specs for echo, ls, cp, grep, tar, git, and java.

### Dependencies

- `@coding-adventures/state-machine`: `file:../state-machine` — provides
  `ModalStateMachine`, `DFA`, and `transitionKey` for parse mode tracking.
  Transitively provides `@coding-adventures/directed-graph` for graph operations
  (cycle detection, transitive closure).
