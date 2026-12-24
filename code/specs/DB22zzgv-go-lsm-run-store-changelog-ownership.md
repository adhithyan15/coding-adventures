# DB22 — Give Store history a registered sharded owner

## Inputs and gate

The Store runtime contract is already recorded in the source branch at `code/specs/DB22zzga-go-lsm-run-store-copy-safe.md`. Keep that runtime spec and its API/behavior boundaries intact. This metadata proposal would be a separate spec at `code/specs/DB22zzgv-go-lsm-run-store-changelog-ownership.md`. The `gb` prefix is already used by `DB22zzgb-go-lsm-store-journal-binding.md` in the retained #22490 product, while `gv` is absent from the source branch, current public main, and that retained product.

The inspected original is `2766d6a7e248cdbfe087ca7a0f306ccc0906bcbf`, clean on `codex/go-run-store-copy-safe`. #22500 has now squashed onto public main as `e57ddcc4d3c4c9f872678687a4f0707258ee047f` (parent `aeda455ebe25d0120f469e46b27571fa65e81fd1`). The PR head `abba237ea8044e193e9289b034e5e824e5716a12` is not an ancestor of the squash; compare actual trees and do not claim otherwise.

A fresh read-only merge preview of exact `2766...` plus `e57...` yields tree `c9df6b3857e55d85c39512f22c9e926faa4ae20c` and six conflicts:

- `code/packages/go/storage-leveldb-directory-lock/tools/check_acquisition_mutations.py`
- `code/packages/go/storage-leveldb-read-write/BUILD_windows`
- `code/packages/go/storage-leveldb-read-write/CHANGELOG.md` (public main deletes the old aggregate; source modifies it)
- `code/packages/go/storage-leveldb-read-write/tools/check_locked_create_inventory_mutations.py`
- `code/packages/go/storage-leveldb-read-write/tools/check_locked_create_receipt_mutations.py`
- `lessons.d/a-typed-nil-from-a-collaborator-is-still-a-missing-resource.md`

This preview is for planning only. Before any live merge, re-read actual source ownership/status and recompute the exact merge preview, protected-source invariants, conflict paths, and needed-object availability. Any change from this preview or any unreviewed conflict stops for a new root decision. Do not reuse the pre-#22500 `aeda...` preview.

The virtual merge differs from current main in storage Go source only in the #22277 Store copy-fix: the three production files `storage-lsm-run-store/store.go`, `reader.go`, and `writer.go`, plus the `store_test.go` regression changes and new external-API `store_copy_external_test.go` (the Store module has no `go.sum`). No other storage Go/module files differ in that preview. Keep those source changes, including the private shared owner and Writer/RunReader issuer identity, while preserving current main's Model/Replay/Codec/directory-lock/read-write/inventory behavior and all its other incoming changes. Do not copy an unpublished runtime tree or resolve broad conflict sets with whole-file ours/theirs.

## Concrete current-main resolution proposal

This is a proposal only; do not resolve the merge before a fresh root-approved plan. For the six preview conflicts, the incoming e57 versions are the intended sources after the identity checks below:

- The directory-lock acquisition runner and both read-write create mutation runners have ASTs identical between source 2766 and e57. The incoming versions are formatting-only differences; retain the exact e57 blobs and preserve their semantics.
- Preserve e57 `storage-leveldb-read-write/BUILD_windows`, including the published portable selector.
- The source read-write aggregate is 2,495 bytes, SHA256 `fb62e3fb2634d5dd4fb6edc8f2163fa24f18102e0162e6fdb45ac04ceebb5bb1`, and is the older #22500 history. Current e57 has 15 published files in `CHANGELOG.d` (14 numbered shards plus `_meta.md`) reconstructing a 14-entry, 2,652-byte projection, SHA256 `8d219afd0692a8aae108e2f14b5dfddbf494d35f2481fd03ffcb4eea428d98f4`, including the later #22509 validation wording. Preserve every current e57 shard byte-for-byte and keep the generated aggregate untracked. Before acceptance, compare source entry identities against the e57 projection and prove every source entry remains represented; stop on any source-only entry or unexpected mismatch. Never regenerate current main history from the older aggregate.
- Preserve the exact e57 typed-nil lesson blob.

The preview's storage-source difference from e57 is only the Store fix: production `store.go`, `reader.go`, and `writer.go`, plus the `store_test.go` regression changes and `store_copy_external_test.go`. The Store module has no `go.sum`; other storage Go/module files remain e57-identical. Any actual preview or blob difference stops for review.

## Existing history and exact scope

On current main, `code/packages/go/storage-lsm-run-store/CHANGELOG.md` is 614 bytes with four published bullets, SHA256 `457692532d096bfa29066ff29e5b6feb8e989a17fdee6a9fe2566ef358da496e`. The original source version is 822 bytes with five total bullets, SHA256 `bd2f02531ffed68c04bdd1c36344804dc4ceff21491f20dd8bb97055430920dd`. Its only text difference is the existing Store copy-safe bullet at the top. In the newest-first source list, this is the **leading feature bullet and fifth total entry**; the four published entries follow in their original relative order and retain their exact bytes. Preserve all five entries byte-for-byte. Do not add another changelog entry to manufacture separation between runtime and metadata commits.

The existing runtime spec remains the authority for behavior. Current e57 has no Store changelog plan, path-specific floor, or Books workflow guard. This metadata spec should authorize only:

- one `DOC_SHARD_PLANS` record for `code/packages/go/storage-lsm-run-store/CHANGELOG.md`, with `headingLevel: 2`, `newestFirst: true`, and `entryShape: "bullet"`;
- one path-specific small-document floor for this Store changelog;
- the two exact Books workflow guard entries below;
- generated `CHANGELOG.d/_meta.md` plus five canonical numbered shards, with the aggregate absent from Git's index; and
- focused tests in `code/packages/typescript/human-language-data/tests/doc-shard.test.ts` for plan uniqueness, floor, and byte-exact history, plus a README validation note only if needed to explain ownership.

Do not change runtime Go, `go.mod`, capabilities, public Store APIs, global shard policy, another plan or floor, unrelated guards, or another package's history.

## Floor semantics

The registered sharder test uses strict `toBeGreaterThan`. Set `SMALL_DOCUMENT_FLOORS["code/packages/go/storage-lsm-run-store/CHANGELOG.md"]` to **4**, so the existing five-entry document passes because `5 > 4`, and removing any entry fails. Keep the global `MIN_SHARDABLE_ENTRIES` at 10. Do not use a value of 5: strict `> 5` would reject the required five-entry history.

## Books workflow guard entries

Add each path once to the existing arrays, preserving all current jobs, permissions, other entries, and behavior:

- `doc_shard_globs`: `code/packages/go/storage-lsm-run-store/CHANGELOG.d/*.md`
- `tracked_doc_monoliths` (the `git ls-files` aggregate guard): `code/packages/go/storage-lsm-run-store/CHANGELOG.md`

Add a focused assertion `DOC_SHARD_PLANS.filter((plan) => plan.path === STORE_PATH).toHaveLength(1)` so both a missing Store plan and a duplicate Store plan fail. Also assert this entry's exact shape and the value-4 path floor. Workflow and aggregate checks must reject missing/duplicate guards and a tracked generated aggregate.

## Migration and evidence sequence

After the publication gate and exact spec approvals, use a separate metadata-only reconciliation commit. Compile the repository's existing doc-shard CLI graph from this Store worktree and prove its `defaultRepoRoot()` resolves to the intended Store worktree. Use its registered exact-path `--shard` operation to migrate the source's existing five-entry aggregate; never call a new or unregistered path.

Before accepting the migration, verify all of the following from the actual compiled CLI and Git index:

1. The CLI check passes for the exact Store changelog target and rejects an unknown/unregistered path.
2. The five shard bodies reconstruct to the exact 822-byte source aggregate and SHA256 above; the four existing published entries and copy-safe fifth entry retain their exact bytes and order.
3. Exactly `_meta.md` and five numbered canonical shard files are tracked for the Store package, and the generated aggregate is not tracked. A locally rendered aggregate may exist only as generated/ignored validation output and must be removed after its bytes are retained for evidence.
4. The registered CLI can reconstruct the history byte-for-byte after the aggregate is absent. Do not claim a whole-repository sharder suite pass if sparse checkout prevents it; report exact per-command availability and failures.
5. The only sharder changes are this path's plan/floor, its two Books guard entries, focused ownership/history assertions, and generated shard metadata. The global floor and every unrelated plan, floor, guard, history shard, and owner remain unchanged.

Keep the normal public-main integration commit separate from the metadata reconciliation commit. The Store runtime implementation already exists in the original source branch; metadata migration must not modify it. Any later README/changelog wording must describe the existing Store behavior and owner boundary from `DB22zzga`, without broadening concurrency, backend-sharing, physical cleanup, or namespace claims.

## Existing Store recipe scope

On source 2766, both `storage-lsm-run-store/BUILD` and `BUILD_windows` contain one unit/coverage command, one race command, one vet command, one mutation-runner command, and three fuzz commands: `FuzzRunStoreBoundedAttempts`, `FuzzOpenWithReceiptAdmissionModel`, and `FuzzCopiedStoreQuotaModel`. The copy-safe quota fuzz is in both host lists. Store test files have no OS-specific skip guard. This metadata change must not alter either recipe. A Linux-host `BUILD_windows` run is not native Windows evidence; native Windows acceptance requires the actual Windows CI job.

## Review boundary

This proposal must be committed as a spec-only change and accepted by Root and the independent reviewer at the exact full Git SHA before adding the Store sharder plan, floor, workflow guards, or shards. After metadata acceptance, review the exact merge-result/index and protect incoming main's Model/Replay/Store/Codec/directory-lock/read-write behavior; do not resolve conflicts by broad ours/theirs replacement. Recompute all proof values from the final frozen bytes. No push or PR is part of this draft.
