# CI-S20 dual-format changelog guard: verification receipt

Issue: #24281. Source base: `main@a9625f6f09e6bf73f5b7962adbda078a85f8a2dd`.
Warehouse branch: `warehouse/ci-s20-dual-changelog-2e638071-c0b5-4ad2-a0c3-c69c6fd29bf3`.
The guard source/tests/lesson plus relocated Go graph plan have pre-receipt
tree `71c97c33bff8bf914b0e8320da043ec7c461e710`. The disposable full-tree
commit `5f05236dc60a9bbe1d366c83b585793247673cba` had that exact tree.

## Reproduction and scope

- On original main, disposable commit `09644b39407222e105ac8e8f5c5c87e6fc3cc2af`
  appended only to Go graph's tracked monolith. The old production CI-S20
  `check --rev ... --base-ref main` exited 0 and said `no new violations`
  (log SHA-256 `ac235026225e0bf31540976b1c61fd44c83acf38e9978ef1c623271ec428af90`).
  The new checker, with the same commit and base, exited 1 with one R6 finding
  (log SHA-256 `77b06224b8df832c2e9e5275d482bc610f459bd2f4e210efa432cbb7f955a726`).
- Real-Git tests committed appends to each of the four inherited dual-format
  packages, plus new dual, old monolith gaining shards, case-only rename,
  changed-byte re-add, symlink replacement, shard removal, and a baseline edit
  that attempts self-authorization. Sharded-only, monolith-only, and no-base
  behavior were checked. Focused unit and production-adapter suite: 55 tests
  PASS (log SHA-256 `45d4997769d9493e4c24578ea101aeed8eb04a30ddb4fa23034dc21a95fea77c`).
  The receipt-inclusive disposable commit
  `906758b2e48ed56e686cfb26387655a11ce67944` reran the same 55 tests
  with source/test blobs unchanged (log SHA-256
  `63454317864b3fc3db75f622be94780f6da48ab12fb70ac7528d1363a83858de`).
- Go graph's pre-existing `bridges.md` full blob remains in parent history;
  normalized rank 00200 preserves its bullet body byte-for-byte (body SHA-256
  `9dfcedbf60627bae0ccf406f251e4b905ccd33752549e6572fd36437023acd90`).
  The separately generated `_meta`+rank 00020+rank 00010 render SHA-256
  `df5a9bcd393ea7f2f66d90fa5387bc4fac868849b2f6c2696fb6a2faeba4c381`,
  exactly the old monolith. The complete view renders the bridge first, then
  legacy Unreleased and 0.1.0; its SHA-256 is
  `ae9f9151cd14102d85f6aa2e4de72dbb2b7abcb96d566963d66a267d78390c39`.
  Independent rank audit covered 26 Go graph warehouse refs and 15 open PR
  file lists; rank 00200 was free. Three other inherited dual-format packages
  remain migration debt under #24281, protected meanwhile by exact merge-base
  path/mode/blob identity.

## Exact-tree gates

The complete disposable checkout was nonshallow; its index and source tree
matched `71c97c33bff8bf914b0e8320da043ec7c461e710` before the plan run.
Global compiled doc-shard check exited 0 (empty log SHA-256
`e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`).
CI-S20 exited 0 with inherited stale-baseline warnings and no new violations
(log SHA-256 `ac235026225e0bf31540976b1c61fd44c83acf38e9978ef1c623271ec428af90`).
Lessons/quirks validated 3,450/15 shards with zero problems; build-tool
boundary sync and 328-file corpus validation passed. Their log SHA-256 values
are `9e06c274161be326ac8d87273fb1863062fe886b75b54d7391eacd57f2b115ef`,
`7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`,
and `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`.
Go build-tool was compiled with task-owned official Go 1.26.1, archive SHA-256
`031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a`.

| Normal validated diff | Discovered / changed / affected | Special jobs true | Plan JSON SHA-256 |
| --- | --- | --- | --- |
| Migration vs main | 6,539 / 2 / 11 | human-language-corpus (1/33) | `9c1a65fff8f7e4a8c6821f7066822e0e5bc9414ceca2ab821d618b13a8692058` |
| Guard vs migration | 6,539 / 1 / 8 | contracts-adj-stdlib, human-language-corpus (2/33) | `1d9365164065dca2d46dda7e0c6b3b2023016ac6b23247d5f85a6bcba5c1af0a` |
| Combined source vs main | 6,539 / 2 / 11 | contracts-adj-stdlib, human-language-corpus (2/33) | `bcf51337d54913acc44897ae6344c88db532125f14cda20b161216c54cee7a93` |

The corresponding plan log SHA-256 values are, in table order,
`6cb86ebc016a5cedb257f1c03d05644c72f78e3d848a4a3fdf8f9c18ce926670`,
`7b0805f8cabd82c0a371307abe8a3a59254ac437fec02fa59dcf438597adf825`,
and `3511b185b28295394b5acd5cc0be853f5c6386fdb9d47dd93730446e6a4f9023`.

All three plans validated 77 Starlark BUILD files and orphan checks. Optional
Java/Kotlin/Dart build-tool conformance, NN49, OS suites, and Forme were false.
The corpus job follows the changed human-language-data package. ADJ was selected
by the registry's broad `code/scripts/tests/**` path even though these are
CI-S20 tests; that separate CI-efficiency defect is tracked in #24354. This
receipt does not call the combined plan quiet.

Independent review found no merge-tree conflict against the nine checked
queued corpus, selector, Python/Rust graph and Go bipartite heads after moving
the Go plan to its Go-adjacent anchor. Dormant Go graph release branches that
already edited this changelog will need restacking.

## Release boundary

CI-S19's current preflight rejects deletion of the on-main unranked
`bridges.md`. The separate reviewed legacy migration validator at
`warehouse/ci-s19-legacy-shard-migration-main@6b9caaeb2007fbae95a8166baa5b556e29e94f34`
is not on main. Its present manifest requires a rank 00140 body-only bridge
replacement after monolith migration, whereas this branch has a rank 00200
level-2 replacement before monolith migration. This branch is warehouse
deliverable; it is not yet queue-ready. Release needs a separately reviewed
trusted-base manifest extension merged to main; a candidate branch cannot
authorize its own exception. The extension must preserve protection for all
unlisted, ranked, `_meta.md`, and `BACKLOG.d` deletions. Issue #24355 tracks
that bounded extension; the older trusted-base gate must also reach main first.

No SAT proof is claimed: the bounded real-Git controls and exact Git-tree
comparison establish only the stated path/mode/blob behavior.

Independent final source-tree review: PASS at staged tree
`8fcc92763b006c30bd8f76f98471211624c0cb41`. Hosted CI and merge: not run.
