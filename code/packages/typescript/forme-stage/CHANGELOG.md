# Changelog — @coding-adventures/forme-stage

## Unreleased

- Migrate test suite from `vitest` / `@vitest/coverage-v8` to `@coding-adventures/test-bootstrap` and native `node --test --experimental-transform-types --experimental-test-coverage` with `tests/resolve-ts.mjs`, and add `BUILD_windows` / `# build-tool: deps=typescript/test-bootstrap`.

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line targeting kernel API v2; see the [`forme-types` migration guide](../forme-types/MIGRATION-v2.md) for the breaking `RenderedPage` provenance and stage/plugin version changes.

- Add optional `Stage.implementationIdentity` so plugin manifest/entry hashes
  participate in cache and revision-ledger identities even when a third-party
  package fails to bump its semantic version.
- Add bounded storage and absolute-filesystem read methods for mediated
  untrusted runtimes. Implementations return complete values up to the limit,
  reject larger values after at most `limit + 1` bytes, and never truncate.

## 0.3.0 — 2026-09-19

### Added

- Effectful stages may implement `replay(output, config, ctx)` to declare that
  a validated materialized output fully describes their externally visible
  effects and can be applied idempotently during checkpoint restoration.

## 0.2.0 — 2026-09-01

### Added

- `Stage` accepts an optional typed `inputPorts` map for required named side
  inputs in addition to its default `consumes` input.
- `StageInput`, `PortInputs`, and `InputPortMap` map descriptors to a stable
  `run` input object (`default` plus each named port) without weakening legacy
  single-input inference.
- `defineStage` preserves the named-port generic and infers every payload.
- Source stages may implement `externalState(config, ctx)` to publish a
  versioned, revision-addressed manifest immediately before `run`. The hook
  shares the run context so providers can memoize one coherent observation.
- `ExternalStateManifest` and `ExternalStateEntry` define the portable
  locator/identity/content-revision contract used by incremental scheduling.

## 0.1.0 — 2026-05-15

Initial release. Implements FM01 §3-4 — the Stage contract and the
StageContext bundle every stage receives.

### Added — Stage contract (FM01 §3)

- `Stage<In extends KindDescriptor, Out extends KindDescriptor>` —
  the universal contract every pipeline package implements. Generic
  over input/output kind descriptors so TypeScript infers `run`'s
  parameter types from `consumes`/`produces`.
- `StageOutput<Out>` — union of `KindPayload<Out>`, `Promise<KindPayload<Out>>`,
  and `AsyncIterable<KindPayload<Out>>`. Stages match their declared
  output shape (Stream-declared = AsyncIterable; otherwise single value).
- `JsonSchema` type alias.
- `defineStage(s)` — type-narrowing identity helper. Runtime no-op;
  preserves the precise generic parameters TypeScript would otherwise
  widen.
- Optional `init(config, ctx)` and `dispose(ctx)` lifecycle hooks.

### Added — StageContext (FM01 §4)

- `StageContext` interface with all 11 named members.
- `StageInitContext` for `init`/`dispose` (omits per-invocation
  cancellation/cache; adds validated `config`).

### Added — un-gated facilities (default impls)

- **Logger**: `consoleLogger({level?, write?, now?})` writes structured
  JSON lines; `silentLogger()` drops everything; `child(fields)` for
  scoped loggers. Five-level ladder (`LOG_LEVELS` frozen tuple).
- **Cancellation**: `createCancellationTokenSource()` returns a
  read-side `token` and a write-side `cancel(reason?)`. Token exposes
  `cancelled`, `reason`, `throwIfCancelled()`, `onCancel(cb)`, and a
  standard `AbortSignal` for fetch interop. Errors from `onCancel`
  callbacks are swallowed so one bad subscriber can't break others.
  `neverCancelledToken()` for tests/sync stages.
- **Clock**: `systemClock()` wraps `Date.now()` + `performance.now()`
  with a graceful fallback. `frozenClock({timestamp, monotonicStart?,
  monotonicTickMs?})` for reproducible builds.
- **Cache**: `inMemoryCache()` is a Map-backed `Cache`. Coalesces
  concurrent misses by memoising the *promise*; drops entries on
  rejection so retries succeed.
- **Telemetry**: `noOpTelemetryEmitter()` and `callbackTelemetryEmitter(sink)`.
- **Event bus**: `inMemoryEventBus()` — single-process pub/sub,
  handler errors swallowed, idempotent unsubscribe, snapshot-iteration
  so handlers can safely unsubscribe themselves.

### Added — capability-gated APIs (interfaces + denied wrappers)

- `StorageApi`, `NetworkApi`, `EnvApi`, `FilesystemApi`, `ShellApi`
  interfaces matching FM01 §4.8 verbatim.
- `deniedStorageApi()`, `deniedNetworkApi()`, `deniedEnvApi()`,
  `deniedFilesystemApi()`, `deniedShellApi()` — each method throws
  `CapabilityError` with the exact missing capability and the
  attempted operation embedded in the message. The orchestrator
  hands these to stages that didn't declare the matching capability.

### Spec adherence

No deliberate divergences from FM01 §3-4.

### Notes

- The denied AsyncIterable cases (`storage.list`, `storage.watch`)
  throw on the first `next()` call rather than at subscription time —
  the alternative would let stages start an iteration loop they
  couldn't actually consume.
- `EnvApi.get`/`getOrThrow` and `FilesystemApi.homeDir`/`tempDir` are
  synchronous per the spec, so the denied wrappers throw directly
  instead of returning rejected promises.
