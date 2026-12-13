# Changelog

## Unreleased

- Fix an unhandled `EPIPE` 'error' event (a macOS CI flake that failed the
  whole Vitest run during "fails closed when a capability stream pump ignores
  bounded cancellation"). When the plugin process exits while a frame is in
  flight, Node reports the broken pipe both to the write callback and as an
  'error' event on the child's stdin, and nothing listened for the event.
  `RpcPeer` now always listens on its input stream and treats an error there
  as a failed transport (`fail()`: every pending request rejects), matching
  how the read loop handles a broken output. Added a regression test that
  emits EPIPE on an input with no other listener (it fails without the fix).

- Fix an unhandled `ERR_STREAM_PREMATURE_CLOSE` rejection (a Windows CI flake
  that failed the whole Vitest run). The detached plugin-stderr reader now
  treats the premature close caused by session disposal, such as retiring a
  stream session after early abandonment, as expected teardown; any other
  stderr failure is routed into the fail-closed fatal path. Added a
  deterministic regression test that keeps stderr open until disposal.
- Build one immutable host-wide registry for built-in and contributed kinds,
  rejecting duplicate names, missing parents, and subtype cycles before any
  stage resolves. Cross-plugin stage references use the same frozen descriptor
  snapshots that the orchestrator receives for compatibility checks. Bound
  contributions to 1,024 kinds per plugin and 4,096 per host, charge manifest
  source bytes to the aggregate discovery budget, and retain the registry cap
  for direct builder callers.

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line targeting kernel API v2; see the [`forme-types` migration guide](../forme-types/MIGRATION-v2.md) for the breaking `RenderedPage` provenance and stage/plugin version changes.

- Reconcile host documentation with the completed Extensible v1 milestone,
  including implemented installer/sandbox ownership and the fail-closed limit
  of manifest-plus-entry signatures for external config schemas.
- Bridge `ctx.storage.watch` as a bounded host-owned capability stream instead
  of a materialized response. The runner explicitly starts and cancels each
  handle, and run cancellation, completion, disposal, or protocol failure
  closes every outstanding watcher.
- Let product callers load `grants.toml` for every discovered plugin in the
  same snapshot pass, granting nothing for missing or stale manifest hashes
  and rejecting malformed authority before any stage can resolve. Discovery
  and authority loading accept an `AbortSignal` and check it throughout their
  bounded filesystem walks.
- Exported the verified config-schema snapshot type used by production sandbox
  process factories.

- Add strict bounded codecs and fail-closed filesystem persistence for the
  user trust store and manifest-bound per-plugin capability grants.
- Publish authority files through restrictive same-directory temporary files
  and atomic rename while rejecting symlinked, multiply-linked, oversized, or
  non-canonical inputs.
- Make discovery and ignored-signal escalation coverage deterministic across
  POSIX and Windows hosts, and accept a clean natural child exit as successful
  bounded abandoned-stream cleanup without requiring a redundant kill signal.
- Give the discovery candidate-limit filesystem fixture enough time on
  contended Windows CI while keeping the production limit unchanged.

## 0.1.0 — 2026-09-27

- Add deterministic manifest discovery and `StageRef` resolution.
- Add bounded Content-Length JSON-RPC framing and bidirectional requests.
- Add handshake/announcement parity, lifecycle, streaming, diagnostics,
  capability mediation, cancellation escalation, and crash isolation.
- Require an injected process launcher to attest sandbox isolation and the
  exact verified manifest/entry identity; no unsandboxed production fallback
  is provided.
- Bind host APIs to the active run ID and the intersection of manifest,
  policy, and per-instance grants; authorize every network redirect.
- Bound discovery snapshots, wire allocations, mediated byte transfers, and
  response bodies; retire sessions on cancellation, protocol failure, crash,
  timeout, or early stream abandonment.
- Accept trusted bounded capability backends through `capabilityApis` for
  end-to-end orchestrator execution.
- Bridge stream inputs for both streaming and single-output stages, and
  round-trip `Uint8Array` payloads with a collision-safe bounded wire codec.
- Defer live storage-watch mediation to FM-B015 rather than materializing an
  unbounded iterator; finite storage listings remain bounded snapshots.
- Validate config schemas before they reach the permissive runtime validator,
  cancel redirect bodies, and fail closed on cross-origin or replay-sensitive
  redirects.
- Recheck opened plugin files against their quiescent host-managed discovery
  root; FM-B015 owns atomic immutable installation roots.
- Snapshot config schemas during discovery, hash exact bytes, bind the digest
  into stage identity and launcher attestation, and reject unsigned auxiliary
  schema claims from signed plugins until FM-B015 package signatures exist.
- Bound decoded output queues by bytes as well as item count, discard buffered
  values on failure, and enforce lifetime plugin-log byte and entry budgets.
- Keep iterator and process cleanup bounded when upstream `return()` throws or
  an abandoned-stream cancellation write stalls on plugin stdin.
- Wire the host's manifest/signature prerequisite chain into downstream
  standalone BUILD recipes so clean CI plans remain reproducible.
- Parse `Content-Length` headers with a bounded linear scanner, avoiding
  attacker-controlled regular-expression backtracking in the trusted host.
