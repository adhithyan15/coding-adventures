# TypeScript collection release-closure verification

## Source and artifact scope

This docs/tool item starts with spec-only commit
`5b66306ec53f4db12938b3a447e41acb94925ce9` on
`origin/main@b674d4713b34257f629c733c04d2e6391260998f`. The six exact
candidate refs, package-tree IDs, versions, export targets, runtime
dependencies, release order and tarball SHA-256 values are pinned in
[`data/ts-collection-release-closure.json`](data/ts-collection-release-closure.json).
It uses the earlier publication audit
`warehouse/typescript-collection-publication-audit-main@aeb5cc0cdab42eec19d66e4843b70a606fc316c9`
and HashSet release-candidate fix
`warehouse/typescript-hashset-release-candidate-latest-stack@50157087d27b025d549bc06dd9d36bf45d0e9226`
without repeating their unit, property/model, replay/fuzz, or SAT feasibility
work.

Each source was checked out from its exact ref and built using `npm ci` and
`npm run build` only. The HashMap package tree at its own durable OA ref
`00c4acc32a2289dfc945ecb94926cbbf5aa1788c` and inside the HashSet
candidate stack are byte-identical (`d3fd8e9f2274da6af6640b8d6debd89fed8583d4`).
The five independent packages were packed from their built source directories;
HashSet was packed **only** from the whitelisted staging directory produced by
`pack:release-candidate`. All six tarball checksums reproduced the record.
No source package tests were rerun for this closure item.

## Combined gate

`code/scripts/verify_ts_collection_release_closure.mjs` validates the record
against local Git package trees and exact tarball bytes, parses the packed
manifests and entry points, checks versions/exports/runtime dependencies, and
requires HashMap `0.3.0` before HashSet `0.1.0` with the latter's sole runtime
dependency `@coding-adventures/hash-map: ^0.3.0`. A changed HashMap checksum,
reordered Map/Set, and a reintroduced local runtime link each made the gate
fail before consumer installation.

The gate then installed **one tarball per empty consumer** with a fresh npm
cache and a registry URL bound to `127.0.0.1`. The first five packages used
offline mode and needed no registry dependency. HashSet installed only its
candidate tarball; npm requested the exact pinned HashMap metadata and tarball
from the loopback registry. For all six, `npm ls --all` exited zero, strict
NodeNext TypeScript compilation passed (`strict`, `noUncheckedIndexedAccess`,
`skipLibCheck: false`), and runtime checks passed for representative public
operations, including both HashMap tables and immutable/both mutable HashSet
variants. Separate fresh-cache negative registries returned missing Map
(`E404`) and only incompatible Map `0.4.0` (`ETARGET`); both installs failed.

The local gate ran on Node 24.22.3 and npm 11.19.1. It emits a machine-readable
summary with per-artifact checksum, install/`npm ls`/TypeScript/runtime status
and loopback request paths. These are installed-artifact smoke checks; the
earlier package verification receipts contain the deeper bounded operation
histories. A metadata-complete full checkout of initial staged tree
`9ae91c69b01c3b7c7f964a420ac6c5516009fd17` contained all 203
`cabal.project` files. `sync-boundary --check` passed with unchanged digest
`e671510de35cc862bec044c2ee627eab831880c0fcce51cd3ad451370692040d`;
`validate-corpus` passed 210 cases and 328 files. Go 1.26.1
`TestBuildToolPortConformanceSelectorsStayIndependent` passed. The actual
Go `-emit-plan -diff-base b674d4713b34257f629c733c04d2e6391260998f`
with normal BUILD-file validation discovered 6,535 packages, reported no
package files changed, and passed orphan checks (29 pending exemptions).
Neutral and optional Java/Kotlin/Dart build-tool conformance were all false.
This docs/tool branch does not cause the planner to select a package build;
the combined verifier was run directly. Native Windows execution was not
performed.

The **remaining release decision** is confirmation that the repository owns
and may publish to the `@coding-adventures` npm scope and that HashMap `0.3.0`
is publicly available before publishing a HashSet that depends on `^0.3.0`.
Anonymous public npm `E404` observations in the prior audit do not answer
ownership. No npm publish, tag, public availability, hosted CI, PR, merge, or
formal proof is claimed. Independent Luna correctness/security review passed
at exact staged tree `ca494834d830b1312adcc7209e56ae825967850a`; remote
verification awaits commit/upload.
