# Changelog — @coding-adventures/forme-pipeline-config

## Unreleased

- Migrated test suite from Vitest to `@coding-adventures/test-bootstrap` and native Node `--test --experimental-transform-types --experimental-test-coverage`.

- Harden declarative TOML evaluation against adversarial multiline strings,
  invalid Unicode scalars and date/time ranges, table-declaration conflicts,
  and control-character diagnostic injection while preserving explicit input
  bounds. Token limits are enforced during both lexer passes before an
  oversized token array can be allocated.
- Reject non-canonical numeric spellings and JSON-only escapes, validate raw
  source controls even inside comments, and restrict multiline continuation
  trimming to TOML-defined whitespace.

### Added

- Add bounded `parseTomlConfig(source)` lowering for FM03's declarative form.
  Kebab-case settings, plugin runtimes, package stage references, open stage
  config, wires, named ports, outputs, TOML scalar forms, and multiline strings
  produce the canonical `PipelineConfig` shape.
- Reject duplicate or conflicting TOML paths, unknown closed-schema keys,
  prototype-sensitive segments, unsafe or non-finite numbers, malformed field
  types, and inputs beyond explicit source, token, assignment, nesting,
  collection, and string limits. Intermediate tables have null prototypes.
- Add differential TypeScript/TOML parity, hostile-input, resource-bound, and
  scalar-semantics tests, plus the TOML lexer/parser build prerequisites.

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line targeting kernel API v2; see the [`forme-types` migration guide](../forme-types/MIGRATION-v2.md) for the breaking `RenderedPage` provenance and stage/plugin version changes.

### Added

- Add validated `settings.pluginRuntimes` entries for absolute Deno, Bun, and
  Python executable/distribution-root pairs used by the native plugin sandbox.

- `validateConfig` rejects multiple explicit wires targeting the same stage
  input port with `MULTIPLE_INPUT_WIRES`. Different named ports may each have
  one producer, while a producer may still fan out to any number of consumers.
- Named target ports must be declared by `stage.inputPorts`, every declared
  port must have an explicit wire, and named output ports remain fail-closed.
  The new diagnostics are `UNKNOWN_INPUT_PORT`, `MISSING_INPUT_PORT_WIRE`, and
  `OUTPUT_PORT_UNSUPPORTED`.
- Validation tests pin default + named fan-in and every error surface.

## 0.2.0 — 2026-05-16

### Added — JSON Schema validation of stage configs (FM03 §2.4 #3)

When a stage declares a non-null `configSchema`, `validateConfig`
now validates the supplied `config` against that schema and surfaces
violations as `CONFIG_SCHEMA_VIOLATION` errors with field-level
paths. Previously the v0.1.0 validator only enforced the *presence*
half of the rule (`CONFIG_REQUIRED`) and deferred shape validation
to "the orchestrator" — but the orchestrator was deferring back
here, so in practice no validation happened. This closes that hole.

### Public API

- `validateAgainstSchema(value, schema)` → `SchemaValidationResult`
  exported. A pure, no-dependency draft-07 subset validator usable
  outside `validateConfig` (e.g. for live editing in the dev server).
- `SchemaViolation`, `SchemaValidationResult` types exported.
- `CONFIG_ERROR_CODES.CONFIG_SCHEMA_VIOLATION` added.

### JSON Schema subset

Supported keywords (a draft-07 subset focused on stage configs):
`type`, `enum`, `const`, `required`, `properties`,
`additionalProperties: false`, `items`, `minLength`/`maxLength`,
`minItems`/`maxItems`, `minimum`/`maximum`, `pattern`, `oneOf`/
`anyOf`/`allOf`. Unknown keywords are silently ignored
(draft-07 forward-compat). `$ref`, `format`, `if`/`then`/`else`,
`propertyNames`, `not` are deliberately NOT supported — out of
scope for stage configs.

### Security

`deepEqual` (used by `enum`/`const`) skips `__proto__` /
`constructor` / `prototype` keys, defence-in-depth against
prototype-pollution attempts via crafted schemas.

### Tests

32 new tests in `tests/json-schema.test.ts` covering every
supported keyword and rejection mode. 5 new integration tests in
`tests/validate.test.ts` confirming the schema check fires
through `validateConfig` and surfaces with field-level paths.

Total: 105 tests pass (up from 68).

## 0.1.0 — 2026-05-15

Initial release. First package of the FM03 orchestrator stack — the
user-authored description of *what to build* (PipelineConfig types,
validator, TS-form loader).

### Added

- `PipelineConfig` interface with `name`, `settings`, `stages`,
  optional `wires`, optional `outputs`.
- `PipelineSettings` — storageRoot, cacheDir, reproducibleBuild,
  maxConcurrency, logLevel, bestEffort, deadlineMs.
- `StageInstanceSpec` with optional `id`, `config`, `capabilities`.
- `StageRef` (`{ kind: "stage-ref", packageName, export? }`) for
  the future FM02 plugin-host flow.
- `isStageRef(value)` predicate.
- `EdgeSpec` and `OutputSpec` for explicit wiring + named outputs.
- `validateConfig(config)` — collects every FM03 §2.4 violation in
  one pass, throws a single `ConfigError` summarising all of them.
  Returns a `ResolvedPipelineConfig` carrying the original config
  plus per-spec resolved instance IDs.
- `ConfigError` with structured `errors[]` array; `name = "ConfigError"`,
  multi-line summary in `message`. Entries are frozen.
- `CONFIG_ERROR_CODES` (frozen) and `ConfigErrorCode` type alias —
  `DUPLICATE_INSTANCE_ID`, `API_VERSION_MISMATCH`,
  `STAGE_REF_UNRESOLVED`, `CAPABILITY_NOT_DECLARED`, `CONFIG_REQUIRED`,
  `MULTIPLE_OUTPUTS_UNNAMED`, `UNKNOWN_INSTANCE_ID`,
  `INVALID_STAGE_VALUE`, `MALFORMED`.
- `loadTsConfig(path, options?)` — dynamically imports a
  `forme.config.ts` and returns its default export. Resolves
  relative paths against the supplied (or current) working
  directory; converts to a `file://` URL for cross-platform
  compatibility. Wraps import errors with the file:// URL in the
  message. Test hook (`importModule` option) for unit tests.

### Historical spec divergences from FM03 §2

- JSON-Schema validation of stage configs was added in 0.2.0.
- The TOML form loader was added after 1.0.0 and now compiles to the same
  `PipelineConfig` shape in this package.

### Notes

- Multiple-terminal detection uses a coarse heuristic: any stage
  whose `produces.name` is in `{DeployArtifact, RequestHandler,
  Feed, SearchIndex}` counts as terminal. The orchestrator's full
  DAG construction (FM03 §3.3) does the precise determination later;
  this catches the common "I forgot to name my outputs" mistake at
  config time.
