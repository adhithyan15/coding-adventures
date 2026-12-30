# CI-S19 trusted legacy shard gate: fresh-main verification

## Source and scope

This is the #24356 base-gate restack on
`main@43c0d476e9880c04adbdef5a83d5b620924b06fd` (tree
`67304d63779a8a45c9eafdd4ff2e0e0ec1024930`). The older reviewed gate
is `warehouse/ci-s19-legacy-shard-migration-main@6b9caaeb2007fbae95a8166baa5b556e29e94f34`,
rooted at `ee48691e18c34f8da1386fcf86b0e6460a726f5b`. Its five added
paths were absent on current main; the existing policy blob was unchanged
(`091813cd3d250d6ddb64fbe405cb60f2635acd14`). The new spec commit is
`cc1d34c1532073fb4467ebad42cbb8c32aac62d0`; the pre-hook source-only staged
tree and disposable complete-tree simulation were both
`0f05f1ce45e9badcaa04d65e2b4e698cecf2f859`.

The four implementation blobs are byte-identical to the older independently
reviewed branch: validator `d1229cce`, 17-group real-Git tests `4af04e52`,
CI-S19 policy `7eef5247`, and approval manifest `590c70cb`. Current CLAUDE
rule 9 uses GitHub Issues for discovered work, so the older branch's new
`VER-BACKLOG.md` row was deliberately omitted. This branch itself deletes no
shard. The bridge-first Go graph history needs separate #24355 review after
this trusted base gate merges; this manifest does not approve that history.

An exact CI-selection audit found that the 17-group file was not previously
invoked by hosted CI. Issue #24356 comment 8228382542 records the gap. This
restack adds only `code/scripts/portfolio_checks.d/ci-s19-legacy-shard-migration.json`
to the existing metadata-contracts portfolio runner, without editing
`.github/workflows/ci.yml`. The reviewed four core blobs remain identical.
The hook-stage complete-tree simulation is `c59b26be2f11a7158c5899ca3e2a918bd9907e93`.

## Executed checks

- `python3 code/scripts/test_ci_s19_legacy_shard_migration.py -v` passed all
  17 real-Git groups, including wrapper-only positive transfer and candidate
  self-authorization, ranked/meta/BACKLOG/unlisted deletion, changed bytes,
  missing intermediate, invalid UTF-8, symlink and missing-ref negatives.
  Log SHA-256: `5164ad7df49e945cd967727869b3ff5dc8a5bcb44fdefce395341f1e26fc69a9`.
- Python compilation and Ruff 0.17.8 check/format passed (Ruff log SHA-256
  `afa20b27dacc9bf0aba3c1d265964c21e04ab42f6e39e2dd4769718ceded003a`).
  The extracted CI-S19 `preflight()` shell block passed `bash -n`.
- The portfolio registry listed the new check and its isolated targeted runner
  executed the same 17 groups successfully (runner log SHA-256
  `07d0a016a02383ecc9b41fb905b7d1d25cdbf5572a1446074cf7dcd57dc6c587`).
  For the exact hook-stage branch, the workflow's non-prose fast guard had
  exit 1 and `metadata_contract_scope.py` returned `required=true` (log
  SHA-256 `23c339501e0cabb8952d4ccfe88ccefd014dbb5efc0798adeba51ae2b6dcfce0`).
  Thirteen selector regressions passed, including a prose-only false control
  (log SHA-256 `518d408dba57751153f6c9262e76b6aaf23ae2650fe183cd65dd9833c0d5e8da`).
- Node 24 package local dependency closure installed successfully, then
  `npm run build` passed (log SHA-256
  `3ae55d42003d3c8e3611f99308b79bc65d1ec368cf61263dee7df7dec6b9f825`)
  and compiled global `npm run check:doc-shards` passed (log SHA-256
  `66dbf6cdf9fd57874ffb054fdfa00d6adb357c4932f4c2b0956123d0b43e6795`).
  An initial build after `npm ci --ignore-scripts` lacked the package's
  sibling-install step and failed on missing paint-package types; the final
  build after `node local-deps.mjs` passed without source edits.
- CI-S20 found no new violations (log SHA-256
  `4f93bc106fef1449b2be58b601ebb25f423301e1f4be48fcc787c5711c034da1`).
  Its 46 existing stale-baseline warnings concern unrelated Python, Rust and
  Mosaic paths; this branch makes no baseline edit.
  Boundary sync passed (log SHA-256
  `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`).
  Corpus validation passed 210 cases/328 files with zero conformance runs
  (log SHA-256
  `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
- Official task-owned Go 1.26.1 built the planner (download tar SHA-256
  `031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a`).
  Normal validated feature-only plan from the spec commit, repeated after the
  mandatory hook, discovered 6,539
  packages, zero affected, orphan checks OK and all 33 special jobs false,
  including optional Dart/Java/Kotlin build-tool conformance; plan JSON
  SHA-256 `f75e3302f25f8a18c10294dfca22938f8de74e6ad835b50e302a5d53554ad72a`
  (post-hook log SHA-256
  `de41f331be2021cbea441f28a27f977d79cf2904841e99ea29f8ec05a077ef0e`).
  Combined normal plan from main had the same counts and flags before and
  after the hook; JSON SHA-256
  `a8d2f3821a1a303a3b80e7e94aa6793c6ddf15df36802ec14edb7b8f0da3618f`
  (post-hook log SHA-256
  `4d927c1cc10d5af156427dc2cb7e5ccdaa5f4ad36bf16534f6c947364d1e81c5`).
  The selected metadata-contracts job is separate from these 33 special-job
  flags and runs the new portfolio check. These plans schedule builds; they
  are not executed package BUILDs.

## Bounds and release state

The finite fixtures and source-blob comparison do not prove all future
migrations safe. A bounded SAT encoding of manifest/path/history states is
feasible, but no solver was run and no proof is claimed. The prior Go-history
simulation belongs to the older branch, not this restack. Independent
exact-tree review passed at staged tree
`fb8f528eb6faaef9b0cac0646f2e94624f3c7dd4`; this final receipt edit only
clarifies that the metadata-contracts job runs despite all 33 special flags
being false. CI-S19/security preflight, remote upload and hosted CI are
separate gates. No PR or merge is claimed here.
