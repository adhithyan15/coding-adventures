# Changelog — @coding-adventures/forme-types

## Unreleased

- Migrate test suite from Vitest to `@coding-adventures/test-bootstrap` and
  native `node --test` with `--experimental-transform-types` and
  `--experimental-test-coverage`.

- Add the small read-only `KindRegistry` and `RegisteredKind` contracts used by
  the plugin host and orchestrator to share immutable extension-kind ancestry.
- Reconcile the kernel documentation with the shipped FM04/FM05 split: the
  minimal style/interactivity shapes are deliberate leaf-level compatibility
  envelopes, while the normative schemas and validators live in their
  dedicated packages.

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line targeting kernel API v2; see the [`forme-types` migration guide](../forme-types/MIGRATION-v2.md) for the breaking `RenderedPage` provenance and stage/plugin version changes.

### Added

- `TerminalBuffer` v1.0 and `TerminalDegradation` make ANSI output,
  backend losses, exact style usage, assets, a content/config revision, and
  canonical source provenance first-class.
- `AssetRef.sourcePath` optionally carries the normalized storage-root-relative
  locator produced by filesystem reference resolvers.
- `AssetRef.urlSuffix` preserves authored query strings and fragments across
  fingerprinted emission without folding them into filesystem identity.
- `ProvenanceContributor` and `OutputProvenance` model every logical/revision
  input behind a rendered output. `RenderedPage.provenance` is required, the
  temporary `source` producer field is removed, and the kind descriptor
  advances incompatibly to `2.0` with kernel API v2 refusal at host boundaries.
- `AssetRole` now includes `script`, and `RenderedPage.islandModules` pairs
  exact `IslandId` usage with reviewed module identity and SHA-256 bindings.

## 0.1.0 — 2026-05-14

Initial release. Implements the FM01 §2 kernel types.

### Added

- `KERNEL_API_VERSION = 1` — the kernel-API stability marker.
- `KINDS` tuple and `KindName` union covering the original 13 built-in kind names.
- `KindDescriptor` interface — the runtime type tag for a kind.
- `Kinds` canonical descriptor object (one per built-in non-Stream kind).
- `streamOf(inner)` and `isStreamDescriptor(d)` — Stream meta-kind helpers.
- `JsonValue`, `ReadonlyRecord` utility type aliases.
- `LogicalId`, `RevisionId` branded type aliases.
- TypeScript interfaces for all 12 built-in kind shapes:
  `ContentSource`, `ContentNode`, `Collection`, `Asset`, `Document`,
  `RenderedPage`, `PrintForme`, `RequestHandler`, `SearchIndex`,
  `Feed`, `DeployArtifact`, `Stream<T>`.
- Stub `StyleDocument` and `Interactivity` interfaces (FM04 / FM05 will
  replace these without breaking field names).
- `EMPTY_STYLE` and `EMPTY_INTERACTIVITY` sentinel constants.
- `KindPayload<K>` mapped type and augmentable `KindPayloadMap` interface.

### Spec divergences from FM01

- **Stream descriptors** use a closed-shape `{ name: "Stream", inner: K, version: "1.0" }`
  via the `streamOf()` helper instead of FM01's sketched
  `{ ...Kinds.X, kind: "Stream" }` (which adds a `kind` field outside
  the `KindDescriptor` interface). Cleaner, equivalent expressively.
- **`RevisionId`** uses `blake2b:<hex>` (the monorepo's existing
  from-scratch hash) instead of FM01's `blake3:<hex>`. The `<algo>:`
  prefix keeps the format forward-compatible.
