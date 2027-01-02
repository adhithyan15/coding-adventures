# TIME01 — Monotonic Time Source Contract

## Status and scope

This specification defines a small synchronous time capability for measuring elapsed durations. It is independent of Forme and of any wall-clock timestamp format. It does not provide sleeps, timers, scheduling, UTC timestamps, or a hardware oscillator.

The first package increment is split by role:

- `monotonic-time-source-contracts` publishes the interface and error contract only.
- `monotonic-time-source-performance` implements the contract by wrapping an injected reading function. It does not access ambient host APIs.
- `monotonic-time-source-composition` is the only package that binds the host's `performance.now` operation and supplies that reader to the implementation.
- `monotonic-time-source-test-kit` contains deterministic scripted and faulting implementations and shared conformance helpers. It imports the contracts package, not the production implementation.

Each package has its own manifest, `src`, tests as appropriate, `BUILD`, `BUILD_windows`, README, LICENSE, `required_capabilities.json`, and sharded `CHANGELOG.d` entry. Contracts contain no implementation or host imports. A consumer imports the contracts package only; composition code alone may import the concrete implementation. Test code uses contract types and test-kit doubles.

The first implementation increment covers these four packages only. Forme integration is future-scoped work. Its intended first consumer is end-to-end `runOnce` elapsed-time reporting: `RunOnceContext` would receive the port and `RunResult.elapsedMs` would be computed from two readings. The owning runtime code must import the contract only; its application composition must supply the host-backed source. That later integration must preserve the existing `createOrchestrator` default and exercise an injected deterministic source. It does not make the existing stage-context wall-time contract part of this source package.

## Contract

The public TypeScript surface is:

```ts
export interface MonotonicTimeSource {
  readMilliseconds(): number;
}

export type MonotonicTimeSourceReadingError =
  | (Error & {
      readonly name: "MonotonicTimeSourceReadingError";
      readonly code: "NonFiniteReading";
      readonly value: number;
      readonly previousMilliseconds?: never;
    })
  | (Error & {
      readonly name: "MonotonicTimeSourceReadingError";
      readonly code: "ReadingRegressed";
      readonly value: number;
      readonly previousMilliseconds: number;
    });
```

A source has one opaque origin. Callers may compare readings from the same source to measure elapsed duration; they must not interpret a reading as UTC or compare readings from unrelated instances. Values are finite JavaScript numbers expressed in milliseconds. A later read is greater than or equal to an earlier read from the same source. Equality is valid, including repeated readings during a short operation. The contract does not require integer readings, a particular precision, or a shared origin across instances.

The source reports elapsed time only. Callers must not derive dates, deadlines in wall time, or externally meaningful timestamps from it. A wall-time source is a separate capability with separate units and semantics. The digital oscillator and fixed-step game clock remain separate abstractions.

## Fault behavior

A reader may fail. Its exception propagates to the caller unchanged: it is not swallowed, replaced, wrapped, or converted to a numeric reading. Implementations validate each returned reading before returning it. A non-finite reading or a reading lower than the previous reading from that instance throws the defined `MonotonicTimeSourceReadingError` contract with code `NonFiniteReading` or `ReadingRegressed`; the error carries the offending value and, for regression, the previous value. Equality is accepted. Implementations must not clamp invalid or decreasing readings, silently substitute `Date.now`, or conceal a host capability failure with a fallback. A failure during the end sample of an elapsed measurement remains a failure; the consumer does not return a plausible-looking duration.

The injected-reader implementation invokes the reader once per `readMilliseconds` call and returns the exact valid numeric result. It preserves a thrown provider value and object identity. It tracks the prior reading per instance to detect regression. It throws the defined reading error for non-finite and decreasing values; it does not repair them.

## Performance-backed implementation and composition

The implementation accepts a `() => number` reader through its factory. It has no import of `node:perf_hooks`, browser globals, `Date`, or another ambient clock. It does not cache readings or add a wall-time fallback.

The composition package captures the host `performance.now` method once and supplies a reader that calls it with the correct receiver. If the host performance capability is absent, composition fails explicitly before creating a usable source. If the host call throws, the exception reaches the caller unchanged. The composition package is the sole host-binding package for this source.

## Test kit and conformance

The test kit publishes shared immutable conformance case data and provides a scripted source for exact equal and increasing sequences, and a fault script that throws a supplied error object at a selected read. Tests in each implementation package execute those cases against that real implementation; the test-kit package tests its own scripts and validation behavior. Sequence exhaustion is an explicit test error; it must not repeat a stale value silently. Test doubles have instance-local state and do not mutate globals, prototypes, imported modules, or process environment.

The shared conformance case data covers finite values, nondecreasing order, allowed equality, invalid and regressing values, retained prior state after a failure, and provider failures on first and later reads. Tests in each implementation package verify those cases together with reader call count, unchanged valid return values, and provider-error identity. Negative cases verify that `NaN`, infinities, and regression produce the defined validation error and do not get normalized into success. These tests characterize implementations; they do not claim that the TypeScript interface enforces numeric invariants at runtime.

Future Forme integration tests supply a deterministic test-kit source through the explicit run context, check that the start and end samples determine `elapsedMs`, and check error precedence. Start sampling occurs before stage admission; if it fails, no stage starts. End sampling occurs after successful stage work and required cleanup. If stage work or cleanup has already failed, preserve that failure and do not replace it with a later timing fault; represent elapsed time as unavailable rather than inventing a duration. If there is no earlier failure, an end-sample fault fails the operation and no elapsed duration is returned. The ordinary default composition is exercised through the public Forme factory without replacing global state. No test may patch `Date`, `performance`, a prototype, or a module export.

## Build and publication constraints

Package dependencies follow the role graph: implementations and test kits depend on contracts; composition depends on contracts and the implementation variant; Forme core depends on contracts only; Forme composition binds the source. The contract package has no runtime dependency on Forme, Node, browser APIs, or a host SDK. The performance implementation has no ambient authority. `BUILD` and `BUILD_windows` install the exact local dependency closure leaf-to-root and run the same declared checks without network installation during package execution.

Each package publishes its role-specific export surface and keeps tests, source maps, and development helpers out of the runtime contract surface. The implementation package exports a factory, not ambient singleton state. The composition package owns host selection. Test-kit doubles cannot be imported by production implementation packages.

The first implementation acceptance window is limited to these four packages. It does not change a Forme consumer, rename the existing digital `clock` package, redesign `game-clock`, move stage wall-time/ISO behavior, add generated contracts, or claim completion of the wider verification backlog. Forme integration and any broader migration require their own scoped increments.
