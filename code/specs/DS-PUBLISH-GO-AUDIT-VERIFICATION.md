# DS-PUBLISH-GO-AUDIT verification receipt

**Scope:** read-only source/remote inventory, not an executable release gate. Base and audited remote main: `5972d850c8682fc2ceee4c4686f9458d217b8d13`. Workflow blob `1f432ecf5cc70b423aab1982202b4244855ec831`; VER31a draft blob `26406fc0e91cf11f3b8e4599ea9089057d7b06b9`; graph manifest blob `4fc1ed6e11970be2f4dd08ee8e490725df19a8b5`; HashMap manifest blob `b40d4cbf5416476def606dc71af319ff7cd50820`.

## Reproducible checks

| Check on the pinned tree | Observed result |
|---|---|
| `git ls-tree -r --name-only origin/main code/packages/go \| rg '/go.mod$' \| wc -l` | 628 manifests |
| `git grep -n -e '^module ' -e '^go ' -e '^replace ' -e ' v0.0.0' origin/main -- 'code/packages/go/*/go.mod'`, grouped by manifest path | All 628 have `module` and `go`; 460 have `replace`, 458 have `v0.0.0`; intersection 458. Go directive distribution: 449/140/17/9/7/4/2 for 1.26/1.23/1.22/1.21/1.20/1.26.1/1.24. Comparing `module` to the repository URL plus manifest directory finds seven divergent declarations, enumerated in the audit. This is a structural count, not dependency resolution. |
| `git show origin/main:.github/workflows/publish.yml`, checked at `parse-tag`, dispatch input, and `gate` | Four tag prefixes, only Rust/TypeScript dispatch inputs, no Go gate path. |
| `git show origin/main:code/specs/VER31a-registry-publishing.md`, §§3.2, 3.4, 5.3 | Proposed Go tag/gate/helper is explicitly draft and includes verify-before-implementing qualifications. |
| `git ls-tree -r --name-only origin/main code/scripts \| rg '^code/scripts/go_release_tag.sh$'` | No matching helper. |
| `git ls-remote --tags origin`, filtering `refs/tags/code/packages/go/` | Zero matching remote refs at audit time. This does not probe proxy caches or pseudo-versions. |
| `git show origin/warehouse/go-concurrent-hashmap-variants:code/packages/go/<package>/go.mod` for seven graph/map/consumer manifests | Main graph/HashMap are direct Go1.23 modules; variant modules on the warehouse tree have Go1.26 local replacements and `v0.0.0` siblings. Warehouse commit `eb80874dd8923bf6b8764a28b8ffcec5d0b9edf2` is not main. |

No tagged Go consumer, Go proxy fetch, checksum-database lookup, owner GitHub ruleset inspection, or hosted Go release gate was run. Local `replace`-based consumers from prior data-structure receipts are **not** proxy/registry-install evidence. No tag was created or pushed. The audit does not certify that a module is release-ready or that VER31a has owner approval.

SAT is not applicable to the inventory/release-state question. The audit records observable facts and open controls rather than proving release safety. The branch's `git diff --check`, exact-tree review, and CI-S19 secret-pattern scan are recorded by the finishing commit's `Security-Review` trailer; `gitleaks` is unavailable in this executor.
