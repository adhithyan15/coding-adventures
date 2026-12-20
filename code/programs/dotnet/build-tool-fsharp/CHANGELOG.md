# Changelog

## Unreleased - Dart HashMap source fixture

- Add the Dart hash-map repository-boundary case to the shared .NET source-collection replay.

## Unreleased - fixed-point source boundary fixture

- Updated the F# facade neutral source-collection case roster to consume the new exact fixed-point repository-input fixture through the shared .NET engine.

## Unreleased

- Expand the F# source-collection facade replay to include the Swift hash-map
  consumer's DT18 repository-boundary fixture and the 24-case corpus count.

- Fix two F# conformance tests to pass string element types to xUnit array
  equality assertions, preserving ordered sequence comparison.

- From the shared C# engine: Cargo continuation lines are joined in linear
  time, quoted `path`/`package` keys count, and a crate that resolves itself
  is `DEPENDENCY_SELF_EDGE` with exit status 2 (see the C# build tool's
  changelog).

- Rust resolution, which this front door takes from the shared C# engine,
  now reads path dependencies from `[build-dependencies]`,
  `[build_dependencies]`, every `[target.<cfg>.…]` link table and the
  `[dependencies.<name>]` sub-table form, honouring `package` renames, as the
  Rust paragraph of `code/specs/build-tool-conformance.md` requires. See the
  C# build tool's changelog; F# has no Cargo reader of its own.

- Exposed a no-inline pure CI-gate-selection facade over the shared .NET
  engine. The native F# suite independently replays all eleven neutral
  registry, path, budget, and run-all cases without workflow authority.

- Expanded independent F# facade replay from 16/4 to 20/8 neutral
  source-collection/package-hash cases, including both shared-input consumers'
  before/after digest evidence, without changing production authority.
- Added native facade regressions for self edges, diff cycles, nested roots,
  and empty failure values after the shared core's diagnostic correction.
- Exposed no-inline `evaluateGraph` and `evaluateDiffSelection` F# facade
  functions over the shared process-free typed .NET core. The native F# suite
  independently pins and evaluates all eight graph and twelve diff fixtures
  and checks empty failure values without adding host authority.

- Expanded the F# facade evidence from 13 to 16 neutral source-collection cases,
  including the two exact TypeScript site roots and the foreign-package
  exclusion case shared with the C# engine, plus live discovery evidence for
  exact legacy `unknown/*` site identities and unregistered-site exclusion.

- Added no-inline F# facades for source selection, complete typed registry
  projections and canonical digests, and Hashing-v1 package digests. The F#
  suite independently consumes all 13 neutral source-collection cases and all
  three package-digest cases through those symbols.
- Routed the F# executable through the shared bounded native source-hashing
  engine, including exact repository boundaries, no-follow stable reads,
  complete Git-index evidence, and reverse boundary-diff selection, without a
  duplicate implementation or new runtime fixture authority.
- Added a no-inline native `discoverPackages` facade and independently consumed
  the complete shared discovery-language registry through F#, proving exact
  bucket classification and Dune `_build` exclusion at this front door while
  retaining the single reviewed .NET engine.
- Added `evaluateToolchainSnapshot`, a no-inline pure F# facade over the shared
  .NET toolchain-decision engine, and independently consumed all 11 neutral
  toolchain-detection fixtures through that symbol. The cases pin canonical
  keys, platform-front precedence, affected/null/full scheduling, declarations,
  CRLF-only carriage-return stripping, diagnostics, and resource ceilings
  without adding host or execution authority.
- Added a pure F# orphan-crate validation facade and independently consumed all
  four language-neutral orphan coverage and exemption-ledger fixtures through
  that F# boundary without adding filesystem, Git, process, environment, or
  network authority.
- Required the explicit Unicode 17.0.0 snapshot version at the F# facade and
  independently exercised the shared generated .NET normalization/casing
  substrate through the version-delta fixture. Build, publish, and package
  outputs include the Unicode License v3 notice and declare the mixed MIT and
  Unicode-3.0 licensing.
- Added the first F# build-tool program for the repo.
- Wired the F# entry point and smoke tests to the shared .NET build engine so
  the C# and F# programs stay behaviorally aligned.
- Added a pure F# tracked-artifact validation facade with independent coverage
  of all five shared language-neutral conformance fixtures.
- Extended the shared-fixture coverage to require redacted `EMPTY_SEGMENT`
  diagnostics for trailing slash and backslash paths.

## Unreleased - D21e source-collection fixture inventory

- Update the neutral source-collection inventory pin from25 to26 so the existing
  facade test enumerates the added exact TypeScript snapshot catalog case.
  Preserve all production selectors, fixture bodies and runtime grants.
