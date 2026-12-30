# CI-S19 bridge-first migration extension

## Source and release boundary

This #24355 follow-up starts on reviewed CI-S19 base gate
`warehouse/ci-s19-legacy-shard-migration-restack-main-4ef0c2a1@30e7b748831a588c00f8add974e2f80044a0fa3f`.
The reviewed #24281 candidate is
`warehouse/ci-s20-dual-changelog-2e638071-c0b5-4ad2-a0c3-c69c6fd29bf3@4d2f53a9766dd41dbec06a80b50107cf51775b29`.
Its bridge normalization commit is `5b1405dcbf87d2a97a29315cd456c46eb4d55405`
(parent `d7ec02fa3d210357afb0cac7c6695a09879da041`), before monolith
migration `38d50b8b6c2003419676e156a4e5da4820fed862`.

CI-S19 must run the validator and manifest from `origin/main`, require the
candidate copies to be byte-identical, and refuse candidate-only approval.
The extension may be developed and reviewed on the base-gate warehouse
branch, but is held from release until that gate merges and this branch is
restacked onto its main squash. A child of an unmerged warehouse branch
fails exact-head preflight. #24281 remains held until both gate changes land.

## Exact approved bridge-first history

Preserve the old approved monolith-first, body-only rank-00140 shape. Add a
separate bridge-first approval shape for the same legacy path. Duplicate
paths within either shape, extra deletions and multiple matching approvals
fail. The old entry does not approve the new ordering.

The trusted bridge-first approval pins:

- Regular legacy `code/packages/go/graph/CHANGELOG.d/bridges.md`, SHA-256
  `bdf16b4da83fdf7f640ba8f9fc61f1845ae91be7a7b6e5a5fde5989a573218b7`.
  Its prefix is exactly `# Unreleased\n\n`; the remaining bullet body is
  `9dfcedbf60627bae0ccf406f251e4b905ccd33752549e6572fd36437023acd90`.
- Strict ranked replacement
  `code/packages/go/graph/CHANGELOG.d/00200-UNRELEASED-c00d56f7.md`, whose
  bytes are exactly `## Unreleased\n\n` plus the unchanged body, SHA-256
  `08b9959373a0e2f53f966e5d98c83eb83a0d36fc63e0c805bac0acbb577c45b1`.
  Filename rank, heading slug and digest must agree.
- Original regular `code/packages/go/graph/CHANGELOG.md`, SHA-256
  `df5a9bcd393ea7f2f66d90fa5387bc4fac868849b2f6c2696fb6a2faeba4c381`.
  Migrated `_meta.md` plus rank-00020 and rank-00010 sections, newest first,
  must concatenate to the exact original monolith. The bridge rank-00200
  section is excluded from this projection.
- Final `_meta.md` plus all ranked sections, newest first, SHA-256
  `ae9f9151cd14102d85f6aa2e4de72dbb2b7abcb96d566963d66a267d78390c39`.
  The bridge occurs once, before the migrated old sections.

On an actual first-parent path from trusted base to head, intermediate A
normalizes the bridge while the original regular monolith is unchanged.
Later intermediate B removes the monolith, adds the exact ranked original
projection, preserves the bridge, and registers the reviewed Go graph plan
with `headingLevel: 2`, `newestFirst: true`, and no `entryShape`. The old
rank-00140 path retains its bullet-entry plan check. The head preserves
those sections and aggregate order.
The trusted approval also pins the whole migration-commit plan SHA-256
`fe969b6e2ce614093e2f4292b7071f3e4dc5836466e99908c59fa7d705470df5`
and the reviewed final-head plan SHA-256
`333e667c4914a2e119a97b29934f219363d4fd99d71cfbe31e9e0e61add9a933`.
The final commit moves the Go graph plan entry without changing its fields.
This whole-source pin rejects a fake plan object in a TypeScript comment and
requires new review if a later restack changes that source file.
Final-tree parity alone cannot replace either historical state.

## Verification and bounds

Keep the original 17 real-Git groups. Run a positive that replays the actual
#24281 A then B source/blob sequence on the base-gate lineage; describe the
replay rather than claiming original ancestry. Run the same predicate on
wrong old blob, missing or altered `#`/`##` wrapper or body, wrong rank or
digest, duplicate/missing bridge, wrong aggregate order, absent/inverted
intermediate, missing, comment-only or wrong heading-level plan, and candidate-only
manifest/validator edits.
Reject unlisted legacy, all ranked, `_meta.md` and `BACKLOG.d` deletions.

Run the portfolio metadata runner, global doc-shard/CI-S20/boundary/corpus
gates, normal validated feature and combined plans, security scan and
independent exact-tree review before a held warehouse push. Finite histories
and checksums bound the claim. A SAT encoding of path/content/order choices
is feasible; no solver result is claimed. After the base gate merges,
restack onto its main squash and rerun exact release preflight before queue.
