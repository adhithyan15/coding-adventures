# CI-S19 legacy unranked shard migration gate

## Fresh-main restack

This release restacks the reviewed gate on
`main@43c0d476e9880c04adbdef5a83d5b620924b06fd`. The current main
CI-S19 policy blob remains `091813cd3d250d6ddb64fbe405cb60f2635acd14`;
the five added gate files remain absent, and the existing policy file is
unchanged from the reviewed base. This branch changes the gate and its
verification only, tracked in #24356. It does not delete a shard or migrate
the Go graph bridge.

The bridge-first history extension is separately tracked in #24355 and must
be reviewed against this trusted gate after it merges to main.

## Pinned conflict

On the original reviewed `main@ee48691e18c34f8da1386fcf86b0e6460a726f5b`, CI-S19 blob
`091813cd3d250d6ddb64fbe405cb60f2635acd14` rejects every deletion
under `CHANGELOG.d` or `BACKLOG.d`. CLAUDE.md rule 12 (blob
`c35a84db49070f5c6d620a3f9a0c390a7a1b6d11`) requires a separate
byte-exact migration before editing a monolithic package changelog. The
strict doc-shard parser (blob `eea8c3aebd2d8b7d35918d0f188c309190ccac6f`)
does not recognize Go graph's unranked `CHANGELOG.d/bridges.md` (main blob
`b6efa8c1ce4a2060222ea099d946f3281ede568f`). The reviewed Go Edges
release branch `warehouse/go-graph-edges-parity-release-main@bedd88dbb178fd29e4a770ec9a834e82456efbd8`
migrated the monolith byte-exactly, then transferred only the bridge bullet
after removing its duplicate `# Unreleased\n\n` wrapper to a strict rank-140
shard. Preflight fails solely on deletion of that legacy path (log SHA-256
`2ad5c1787d0b39fe6853b57f6da1af4f0facddfce7576b48353c7c576a073774`).

## Contract

Keep the append-only prohibition for ranked `CHANGELOG.d` shards, `_meta.md`,
and every `BACKLOG.d` shard. An unranked preexisting `CHANGELOG.d` path may
be removed only if a manifest already on `origin/main` approves its exact
old path/content SHA-256, wrapper bytes, strict replacement path/body SHA,
monolith path/SHA, and document order. The candidate branch cannot grant an
exception: preflight reads both manifest and validator from `origin/main`
(or verifies the candidate validator blob equals main). This P0 branch
deletes no shard and can pass the old preflight before its policy merges.

For each approved deletion, verify the base blob, exact wrapper-only body
transfer into one strict ranked replacement in the same directory, name
shape and heading digest, and registration in `DOC_SHARD_PLANS`. Search the
branch history for an intermediate migration tree before the replacement:
joining its `_meta.md` and ranked shards in the declared order must reproduce
the base monolith byte-for-byte. The final view may also include the new
bridge note. Fail closed for ranked/meta/BACKLOG/unlisted/extra deletions,
changed or duplicate body, absent migration tree, malformed manifest and
Git errors. Keep compiled doc-shard, CI-S20, review, secret and trigger gates.

## Verification and limits

Use isolated Git fixtures with a trusted base manifest and actual validator:
positive byte-exact legacy migration; negative ranked, meta, BACKLOG,
unlisted/extra deletion, old-blob, wrapper, body, digest, registration,
monolith and missing-intermediate-tree cases. A candidate-only manifest or
validator edit cannot authorize a deletion. Check the real Go bridge bytes
and migration history independently, then run Python tests/ruff, shell
syntax, full validated build plan, boundary/corpus and security review.
Record exact trees and logs in a bounded receipt. These finite checks do not
prove future migrations safe. No Go Edges release-ready, PR, hosted CI or
merge claim follows until this policy merges and the separate #24355
extension passes its own exact-history review.
