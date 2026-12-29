# P0c qualification on the merged literal CPU parent

Source integration checkpoint `d61c7016379c404e0723eedfe33f75dc85aecc8c`, tree
`ec338b57010acb1575af5e2b51d59a00203f9710`, preserves the reviewed P0c source,
tests, fixtures, grammars, manifest, both BUILD recipes and capability declaration
from `5621a6ba9f124fba47bc88ed97d2c09702489691`. This finishing document does not
introduce a new runtime or matching profile.

## Actual parent integration

P0b PR #24061 merged its exact reviewed head
`ab3f0150b4d3442ec500ae1e489002df31d89699` as squash
`9ea7e08d9fd47b09aa9d082326a21a87a7a9b9c1`. The child merged that final head
first. An independent tree check proved that applying that head to the squash's
first parent produces the squash tree exactly. The squash is an ancestor of
pinned main `0c95abe053a4cc12c989d2c78720f714e5373e41`; only after the final
head and squash parent were incorporated was the justified ancestry bridge used.
The normal merge of pinned main then completed without conflicts.

The stack has multiple merge bases, so its original normal integration
`1a44994552bc5e274eecf9747f872e5819f1c115` is the explicit boundary of P0c's own
feature. The complete text diff before and after restacking is **byte-identical**,
SHA256 `62c816e5ab6f005c16ce3b6a32b19adfda24890cf865b067e6c5515663d750f4`.
All thirteen recursively declared local dependency source trees also remain
identical to the original child. This source-object comparison is not transitive
capability certification. Independent source review passed the exact checkpoint
above; its report is retained in the integration evidence.

## Fresh checks and historical coverage

Complete package BUILD passes 34 tests/doctests: 21 units, four independent
ASCII-set/model tests, the full 69,906-cell class reference, three earlier
literal-reference tests, three grammar/ledger tests and two doctests. Scoped
fmt, all-target Clippy with warnings denied and shipping-library check pass.
Cargo policy passes 71 approved names across 1,898 manifests; only the inherited
Rosie syntax member/lock record was added to the workspace, with existing lock
entries, Cargo profile tables and tracked Cargo configurations unchanged. The
language-only test dependency exception and all capability grants remain unchanged.
Monkey-patch policy reports zero findings; CI-S17 retains seven existing
exceptions; lesson validation passes. Windows BUILD is unchanged and was not
locally executed.

Direct package capability analysis passes nine files / 78,349 bytes. Its four
G-1 dependency warnings remain explicit; they are not waived or represented as
a clean whole-graph analysis. Checks use one Cargo job, no incremental build or
debug information, retaining the recipe's test opt-level 2, debug assertions
and overflow checks. No native benchmark or new external-reference run occurs.

The original isolated native coverage, source bindings and its distinct LLVM
file/unique-row metrics remain in [the historical record](evidence/p0c-coverage/README.md).
The frozen executable, original raw profile, merged profile and full export were
rehashed after this build and remain unchanged. That is preservation of an
earlier source-bound observation, not a relabeled new coverage run or a universal
correctness claim. Original reference fixtures and collector V1/V2 caveats also
remain unchanged.

The [25-member integration manifest](evidence/p0c-restack/MANIFEST.json) retains
both identical patches, the exact ancestry/source proof, independent source
review, fresh logs/statuses, supervisor text and post-build preservation audit.
The source-checkpoint secret scan returned two known false positives: bindings
of a public grammar path to its exact public Git object ID. Every hit was read
and independently matched to the public parent before pushing; it is not labeled
scanner-clean. Independent finishing-tree review and a fresh CI delivery gate
remain required before opening this child's PR.
