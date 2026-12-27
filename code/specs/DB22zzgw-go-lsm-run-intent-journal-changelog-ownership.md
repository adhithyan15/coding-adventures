# DB22 — Shard the durable intent-journal changelog

This specification covers only ownership of the existing package changelog and its byte-exact sharding migration. It does not change the qualified intent journal format, Go API, runtime, capability declaration, build recipe, Store integration, or engine behavior. The journal runtime contract remains in DB22zzg9-go-lsm-run-intent-durable-journal.md.

## Integration source

The normal integration commit is c78408ae1556ab623f4a01de5ce4dc4f701353cb, with parents 145b414817f19e044eda68c86dc4f20fff611ab7 and 2ccd41c7e61b08c8105159eb203890c3d57c5c15. It preserves current public main exactly and adds the nine journal package files, runtime spec DB22zzg9, and six retained source lessons.

At this integrated main, keep the storage-lsm-run-store history as six CHANGELOG.d files, 822 reconstructed bytes, SHA256 bd2f02531ffed68c04bdd1c36344804dc4ceff21491f20dd8bb97055430920dd. Keep the read-write history as sixteen CHANGELOG.d files (fifteen numbered entries plus _meta), 2,933 reconstructed bytes, SHA256 7d47c1698312b3528e2810dc0178cac826948fff066a5aaf07beb2ec8952c609. Its public 00140 entry extends the prior locked-create inventory text with the published Linux and portable Windows controls, and 00150 is an additional public entry. Preserve these current-main bytes and all other document owners when adding this plan.

## Existing journal changelog

The owner is code/packages/go/storage-lsm-run-intent-journal/CHANGELOG.md. Its exact source is 175 bytes, SHA256 b8364aee4d30e8e9c6a9bbd05ca8fd1da51cc969b8a7042632121a157e8d52fe. It contains one Unreleased bullet:

- Add bounded LevelDB-log-backed durable intent evidence with strict cold scan, checked append receipts, and conservative crash-prefix recovery.

The migration keeps this entry byte-for-byte. It does not invent another entry to satisfy the normal sharding floor.

## Plan and floor

Register exactly one plan for the owner:

- path: code/packages/go/storage-lsm-run-intent-journal/CHANGELOG.md
- headingLevel: 2
- newestFirst: true
- entryShape: bullet

Add SMALL_DOCUMENT_FLOORS[ownerPath] = 0. Assert this exact value, not merely that a value is present or positive. The real-document count check is strict: entryCount must be greater than floor. Thus one current entry passes and an empty document fails. Keep MIN_SHARDABLE_ENTRIES at 10 and leave every other plan and floor unchanged.

Add a focused anti-vacuity assertion that exactly one plan has the owner path: DOC_SHARD_PLANS.filter(plan => plan.path === ownerPath).length === 1. It must fail when the record is missing or duplicated. Also assert exact path, heading level 2, newest-first ordering, and bullet shape.

## Workflow guards

Add each literal path exactly once to .github/workflows/human-languages-books.yml:

- Append-only shard glob: code/packages/go/storage-lsm-run-intent-journal/CHANGELOG.d/*.md
- Tracked aggregate path: code/packages/go/storage-lsm-run-intent-journal/CHANGELOG.md

Retain every current main guard entry, job, permission, and workflow behavior. The registered owner must be covered by both deletion prevention and aggregate trackedness checks.

## Migration and acceptance

Registration/tests/guard changes and history migration are separate commits. The metadata specification is committed first and must receive Root and independent reviewer acceptance for its exact full Git SHA before any registry, floor, guard, or shard implementation.

After registration, compile the repository doc-shard CLI in the intended journal worktree and print its defaultRepoRoot. Confirm that root is exactly the current journal worktree before a mutating CLI call. Use the registered CLI on the retained source aggregate. Do not invoke --shard before registration and do not handwrite the generated shard filename. Require one canonical rank-00010 bullet shard plus _meta.md; preserve the source bullet bytes and reconstruct the original 175 bytes exactly. After retaining and checking any temporary generated aggregate, remove only that generated output. The aggregate must be absent from git ls-files in the final migration.

Focused tests must prove: one plan and no duplicates; exact path, level, ordering and shape; floor exactly 0; one entry passes and zero entries fails; both literal workflow guard paths occur exactly once; the new filename is canonical according to the existing CLI; generated history round-trips byte-for-byte; and the aggregate is not tracked. Run focused document/plan/floor/guard checks and CLI --check against the printed root. These focused checks are not a full documentation-suite pass.

## Scope limits

This migration changes only the document registry, the one owner floor, the two workflow guard entries, the existing aggregate-to-shard representation, and this documentation. It does not edit journal Go source or tests, go.mod/go.sum, required_capabilities.json, BUILD, BUILD_windows, README, runtime semantics, or the existing journal contract. If Ruff format checking requires a runner edit, the sole allowed exception is formatting-only change to this package’s tools/check_mutations.py in a separate commit: prove parsed-AST equality against original source 145b, tracked mode 100755, and unchanged command list, then rerun the four affected automation-tool policy checks. No behavioral Python edit is in scope. It makes no claim that the journal is bound to Store identity or physical files, that it integrates with the engine, or that it can discover/delete crash orphans.

## Identity

The proposed spec stem DB22zzgw was checked against public main 2ccd41c7e61b08c8105159eb203890c3d57c5c15 and all 71 spec trees in go-warehouse-run-store-e5d135b-reviewed.bundle; every tree was available and no collision was found. Recheck the public head and retained heads before committing this specification.
