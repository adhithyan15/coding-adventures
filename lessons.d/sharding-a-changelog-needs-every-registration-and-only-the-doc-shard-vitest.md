---
category: CI & GitHub Actions
---

# Sharding a changelog needs every registration, and only the doc-shard vitest suite checks them

**What went wrong.** The venture-browser-windows CHANGELOG.md was sharded
with a `DOC_SHARD_PLANS` entry only. The Windows CI run of
`typescript/human-language-data` then failed three doc-shard tests:
"shard order on disk reproduces rendered section order" (`expected 6 to be
greater than 10`), "names a shard glob for every append-only document", and
"forbids re-tracking the aggregate". `npm run check:doc-shards` passed, so the
sharding looked finished.

**Why.** A sharded document is registered in four places, and only the first
is enforced by the build:

- `DOC_SHARD_PLANS` in
  `code/packages/typescript/human-language-data/src/doc-shard-cli.ts`.
- `SMALL_DOCUMENT_FLOORS` in
  `code/packages/typescript/human-language-data/tests/doc-shard.test.ts`, when
  the document has 10 shards or fewer. Without it the shard-order test uses
  `MIN_SHARDABLE_ENTRIES` (10) and fails for a healthy document. The check is
  strictly greater-than, so the floor is the shard count minus one.
- The append-only deletion guard in
  `.github/workflows/human-languages-books.yml`: a `CHANGELOG.d/*.md` glob in
  the detect job's list, and the aggregate `CHANGELOG.md` path in the
  trackedness gate. Both lists are hand-maintained, and the test compares them
  against `DOC_SHARD_PLANS`.
- The rendered aggregate in `.gitignore`, so the gitignored view is not
  committed by accident.

`npm run check:doc-shards` checks only the plan and the round trip. It does
not catch the three missing registrations.

**Next time.** When a document gets a plan, add all four registrations in the
same commit. Then run the suite that checks them before pushing:
`cd code/packages/typescript/human-language-data && npm ci && npm run build && npx vitest run tests/doc-shard.test.ts`.
