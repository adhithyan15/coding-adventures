### Unreleased — opt-in native snapshot audit receipts

- Add the explicitly selected v2 fixture receipt without changing default or
  explicit v1 bytes. Bind held raw BUILD and selected source identities,
  staged runner/tools, actual source/test-product creation modes, closed plan,
  effective argv, cwd/configuration identities and original tested products.
- Separate the portable private typed encoder from native observation and
  actual handoff checks. Preflight borrowed plan counts and canonical encoded
  sizes before retaining invocation arrays or entering a child. Enforce 192
  KiB snapshot, 256 KiB combined receipt and 16 MiB plan/argv budgets.
- Preserve mandatory tests, quiescence, cleanup, cancellation publication,
  selected output sink and single receipt write. Capture or execution failure
  publishes no precommit payload/result; unsupported versions never retry v1.
- Add direct producer, ownership, mutation and failure controls plus a strict
  static-tool fixture whose exact subtest is independently required by the
  hosted JSON validator. Expected synthetic facts use retained original
  values and an independent standard JSON/SHA implementation.
- Retain the existing hosted sandbox Go test JSON events for seven days,
  identified by OS/run/attempt, including failed runs; missing evidence fails
  retention. Preserve the exact strict subtest outcome and completion marker
  without adding raw config/argv, separate strace or product uploads. The
  marker reports in-memory fixture checks, not externally reconstructible
  configuration identities.
- Keep Python/products adoption deferred and KILN02 schema-1 keys/vectors
  unchanged. Audit identities grant no authentication, deterministic execution,
  complete host/read closure, cache/cutoff, release or Warrant authority.
