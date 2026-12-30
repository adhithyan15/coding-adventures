# ADJ contract direct-input selector verification

Issue: [#24354](https://github.com/adhithyan15/coding-adventures/issues/24354).

## Exact source

- Base: `main@30d5d81c0afacc8d124755f5527235c928d5cc1e`.
- Spec-first commit: `bdff6b243e4a9b8bf7c26710c7efd936a4e03157`, independently reviewed.
- Reviewed source, test, and ranked changelog staged tree before this receipt: `696844101dc9c0f4a47e06bd8fef3b787c2c95e6`. Registry blob `887ceea80054387871f71123b9ce81e793818cd3`, test blob `fb41cc61b06846ce4f30624e6285a4c21316f20f`, shard blob `e8d50079bc8863adeba5e23f551d1463eec620c0`.
- Only the broad `code/scripts/tests/**` path was removed from `contracts-adj-stdlib`; four named ADJ tests, data/scripts, package clauses, force, and registry self-change selection remain. Ranked build-tool shard `00610` was independently checked free against pinned main and relevant queued/warehouse refs; recheck at upload.

## Executed checks

| Check | Result and exact evidence |
| --- | --- |
| Focused Go `internal/cigates` | PASS, log SHA-256 `3064744a2f2f5cf00b000d155f02f5af0968e2d0e7a33e169aa691018a373710`. The evaluator exercises unrelated tests, four named ADJ tests, ADJ scripts/data and package clauses, registry self-change, force, and fallback. |
| Full official Go 1.26.1 `go test ./...` | PASS with task-owned checksum-pinned PowerShell 7.7.1; log SHA-256 `62715ffe2cef4d5cb0c47c26871afb1593ee477e24b02489114bd961470d9233`. Go archive SHA-256 `031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a`; PowerShell archive SHA-256 `a65a8c81e51dbc4d4f492c737b0a0c635444107748bfb470b04819932dde79eb`. `go vet ./...` PASS. A prior run without `pwsh` failed only the inherited hasher generator round-trip because the executable was missing; the tool-equipped rerun passed. |
| Normal validated unrelated test negative | Synthetic child `9b65850308eb64d048f0a11672119a8f3b52169b` adds only `code/scripts/tests/test_ts_file_consumer_guard.py`. Diff base is exact final source simulation `91768d43832d1c244193b9f9ec82433033ed9dd2`. 0 affected, ADJ false, all 33 special jobs false, JSON SHA-256 `47161e3f5ee6d5d156886100e7c281422d1030ccc95ae7798941224d63c29250`. |
| Normal validated direct ADJ inputs | Named ADJ test edit child `3c8d2812fa` and ADJ report script plus coverage data child `e20e3c4f52` each select ADJ alone (0 affected); the resulting plan JSON SHA-256 is `50bf6a71503a1b2aaaeebc1d5d7932ce77816d37b9b926823f28fe80b960002c`. Optional build-tool ports remain false. |
| Normal validated package dependency | `rust/adj-constraint-solver` comment child `ea97caaddc` selects ADJ among 32 affected packages; existing Mosaic and Rust grammar regeneration clauses also select. Optional build-tool ports remain false. JSON SHA-256 `1c286b7366a15cc1a91ec033983a5acc3becd1d1a2261ec03b6a9b95d99547f1`. No Mosaic source was changed. |
| Registry self-change and force | Normal feature diff changes `ci-gates.json`, so all 33 special jobs select by design (16 affected), JSON SHA-256 `a53e93f0f9ab65dc8a92e495b698ce8c812219cb7fb29961054df7fbf3c22d68`. `-force` separately selects all 33, JSON SHA-256 `c976311963b40d1d11f58ea005810a2de12048cf7625bd1c8f472108230ef0f5`. These are one-time registry/force costs, not quiet-CI claims. |
| Receipt-inclusive plan | Synthetic commit `b1f68e19cd` had tree `bbb8c33f6fd34078d0ba26a732d010b96a96d984`, byte-identical to the first receipt-inclusive staged tree. Its normal validated plan against spec commit `bdff6b243e` had 16 affected/all 33 special jobs selected by the registry edit; JSON SHA-256 `6e935e895cafca26ee2a1e9fba7beee25b2aee8ce7f66d64cfc23d37c89412dd`. |
| Global gates on exact ranked source tree | Compiled doc-shard check PASS SHA-256 `66dbf6cdf9fd57874ffb054fdfa00d6adb357c4932f4c2b0956123d0b43e6795`; CI-S20 PASS with inherited baseline warnings only SHA-256 `2053a0f79bb673250463e1864f784d0a4f6b76f6ee53f4ec73795a85449aae17`; repository-source boundary PASS SHA-256 `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`; corpus 210 cases/328 files PASS SHA-256 `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`. Diff whitespace check PASS. |

## Current-main integration

Main advanced to `8aaf3a363f90f684f81e3eeb5667a508f053b89b`. The reviewed feature commit `b86a89ffb9d40156661e361bd900cd2c54fc540b` merged it without conflicts at `bc912b98c430173379d052d325f9743403b28b36`, tree `c6d942b56a073daf805ad7f539ece91f7d16bf48`. Registry, test and ranked shard blobs remain the exact source-reviewed blobs above; the five intended paths differ from current main, and that feature diff passes whitespace check. New-main shards have inherited blank-at-EOF warnings in the merge's first-parent diff, outside this feature diff. A full disposable checkout merge had the same tree.

On that exact merged tree, official Go 1.26.1 with task-owned PowerShell passed `go test ./...`, including main's new `internal/graphdiff/graphdiff_test.go` (log SHA-256 `2f3c363fecf2720a75dd225cc10d639e27915af66dbe1753ba5affcd6220c7a9`). Compiled doc-shard check passed (SHA-256 `66dbf6cdf9fd57874ffb054fdfa00d6adb357c4932f4c2b0956123d0b43e6795`); CI-S20 passed with inherited baseline warnings (SHA-256 `878e34b1b9d84376fe5dfdb05eb905421e3c5ba9bac4fbb6ee818ad96731df27`); boundary passed (SHA-256 `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`); corpus passed with 210 cases/328 files (SHA-256 `bd4534c6d6cea990ca4c14baa80021b6b582b7725ed21d9ecd94bab44706a979`). The normal validated plan against current main selects 16 affected and all 33 special jobs because the registry changed (JSON SHA-256 `c104c95a57aa8fa00d96bbc1e9f83f7c3d75050035b7e881fb22a04def276b68`).

The new targeted selector test was executed with only the old registry blob `8e8d6a347ed9eac8977355107926d1159d792c82` temporarily restored in a disposable sim: it failed on three unrelated-test paths as expected (log SHA-256 `1ba7bf1ae3c314c4e263fc71f4c07d11fe99a03e70a22722651fe5ff0ff762ca`). Restoring the fixed registry blob `887ceea80054387871f71123b9ce81e793818cd3` made the same test pass (log SHA-256 `119b560a0aaf481099aead3433d700b0e3a74c0d519027e092ac20610b9623d8`) and restored the clean exact merged tree. The unmerged corpus prerequisite `warehouse/corpus-comment-only-main@62a4ae10442c7fea45c9475d327f90254108954f` has a conflict-free read-only merge tree `3dd3b1ce1f6c69fc3ead82f34984b201449ec6cf` with this branch; release remains ordered after that fix.

The source has finite path, prefix, package and force predicates, so the executed positive/negative controls cover the relevant selector branches. A SAT encoding would restate these predicates and would not prove the repository's entire dependency graph. These checks establish the listed source and simulation behavior only; no hosted CI, merge, or hardware performance claim is made.

Independent final exact-tree review: passed at staged tree `11c04a146361366eb207ebcfed20cfeafe4d9c21`; only this status line changes afterward.
