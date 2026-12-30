# CI-S19 bridge-first extension: held warehouse verification

## Exact source and release boundary

This #24355 extension is stacked on independently reviewed CI-S19 base gate
`warehouse/ci-s19-legacy-shard-migration-restack-main-4ef0c2a1@30e7b748831a588c00f8add974e2f80044a0fa3f`.
The branch spec-only commit is `81e54104`; its tree is byte-identical to
the historical simulation spec commit `18c68bca92` after a trailer-only
rewrite. The source/test/manifest/hook staged tree
`c7a197684b6d2e344e7c15e505ab4062a06f8de8` equals clean complete-tree
simulation `30f73e4fe5e2914dd9a4ba3aff3f4cf4ce46e06d`'s tree. The
receipt-inclusive simulation `18ed9197d4d6a2bbc486e752edf595d94c37d011`
had staged tree `14efd4fe0e21f864ce8c2709e2132d062f71cd6c`. This branch
does not delete any changelog shard. The reviewed #24281 candidate is
`warehouse/ci-s20-dual-changelog-2e638071-c0b5-4ad2-a0c3-c69c6fd29bf3@4d2f53a9766dd41dbec06a80b50107cf51775b29`.

The existing rank-00140 monolith-first approval remains. A second, separately
validated bridge-first approval pins #24281's rank-00200 wrapper/body,
original monolith and final aggregate, plus whole B/final document-plan
SHA-256 values. Duplicate or ambiguous approvals fail. The test fixture
replays the exact reviewed base, normalization A, migration B and final plan
source blobs in that order on a synthetic trusted-base lineage; it is not a
claim that #24281 is a descendant of this base gate. The ten fixture payloads
are verified against pinned Git blob IDs and source commit/path identities.
Two original upstream payloads with blank lines at EOF are stored as
deterministic base64, then decoded and hash-checked before replay. All other
payloads retain their exact source bytes.

CI-S19's release preflight requires an unmerged warehouse parent to have
merged and the child to be restacked onto its main squash. This exact branch
is therefore a **held warehouse child**, not a preflight-ready request or PR.
After the base gate merges, restack this extension on its squash, recheck
trusted-main manifest/validator behavior and exact gates, then queue it.
#24281 remains held until both gate changes land on main.

## Executed checks

- The existing 17 real-Git groups and nine new bridge-first groups passed
  under the selected portfolio registry runner with `python3 -I -B` child
  commands (log SHA-256
  `52d8ffcd664a2aa710706c72863b69f34d102ec50e411d6ce7c3ecb167970eaa`).
  New negatives use the same `check()` predicate for altered legacy/body or
  heading, wrong rank, missing/inverted intermediate, changed projection,
  duplicate/missing/misordered bridge, unlisted deletion, wrong or comment-only
  plan, candidate-only manifest and validator edits. The older 17 tests remain
  unchanged. Ruff 0.17.8 check/format and Python compilation passed (Ruff log
  SHA-256 `afa20b27dacc9bf0aba3c1d265964c21e04ab42f6e39e2dd4769718ceded003a`).
  Whole staged `git diff --check` passed after the two byte-exact source
  payloads were encoded.
- On the clean full checkout at exact tree `c7a19768`, Node 24 `npm ci`
  with package postinstall local dependencies passed (log SHA-256
  `d38aeb735c591fbdf7354820bae63aff7167a64be6a5ad8cd187ce86d2c57e8f`),
  `npm run build` passed (log SHA-256
  `3ae55d42003d3c8e3611f99308b79bc65d1ec368cf61263dee7df7dec6b9f825`),
  and compiled global `npm run check:doc-shards` passed (log SHA-256
  `66dbf6cdf9fd57874ffb054fdfa00d6adb357c4932f4c2b0956123d0b43e6795`).
  CI-S20 reported no new violation (log SHA-256
  `4f93bc106fef1449b2be58b601ebb25f423301e1f4be48fcc787c5711c034da1`);
  its 46 stale-baseline warnings are inherited. Boundary sync passed (log
  SHA-256 `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`).
  Corpus validation passed 210 cases/328 files, with zero conformance runs
  (log SHA-256 `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
- The exact branch metadata selector returned `required=true` (log SHA-256
  `7bbae4df8fab097fa0b8874fbb02f660fab8052e6cd0a97a6340c57b723f3141`).
  Official Go 1.26.1 (task-owned tar SHA-256
  `031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a`)
  built the planner. The normal validated feature-only plan used historical
  simulation spec `18c68bca92`, whose tree equals branch spec `81e54104`.
  It found 6,539 packages, zero affected and all 33 special jobs false,
  including optional build-tool ports (JSON SHA-256
  `7ab69145bd58d2ec98231282f20ad9e2568e295a1c799a087b01a7dcc8d5273e`,
  receipt-inclusive log SHA-256
  `868d32c02a3d78392ba54b1c74e3592ef4e242235ef9bdfc021522422075df69`).
  The combined plan from **historical** main
  `43c0d476e9880c04adbdef5a83d5b620924b06fd` has the same counts and
  flags (JSON SHA-256
  `a8d2f3821a1a303a3b80e7e94aa6793c6ddf15df36802ec14edb7b8f0da3618f`,
  receipt-inclusive log SHA-256
  `94ebe359a9593dc84dab381409e706465bb7c7e61d97febb64f6806e476f833b`).
  Metadata-contracts is selected separately from those 33 flags and runs
  the portfolio hook. These local plans schedule builds; they are not package
  BUILD executions or a current-main release plan.

Independent exact-tree and added-content security review passed at staged
tree `db2d962b595c0429c13597db1763ae15e3bffc30` for held warehouse
delivery only. The source, tests, manifest, hook and fixture bytes did not
change during the receipt-only review transition.

The finite fixtures and pinned digests do not prove all possible histories
safe. A bounded SAT encoding of path/content/order states is feasible, but
no solver was run and no proof is claimed. CI-S19 scan and remote
verification are separate stages. Hosted CI,
PR opening and merge have not occurred for this held child.
