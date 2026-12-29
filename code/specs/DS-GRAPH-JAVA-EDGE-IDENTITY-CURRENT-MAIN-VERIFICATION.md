# Java graph edge identity — release restack receipt

## Exact source and scope

This restack starts at `main@02d229d388d77a8273df83518f971f67e7c6303a`.
Its Java `Graph.java` blob `82f78fdb8106f3df601e4d6a632bbbaec8fd4972`
matches the old reviewed candidate base. DT00E was committed first at
`a51eb8a8ab857fad2cb8de872207a538f46565f5`. The separate changelog
migration at `031b3018f5c553a6a020120bd4f7b277de72fa63` renders the
original monolith byte-for-byte (SHA-256
`6ea48da8b7234592d1164013a2539d982bdabe6fdcbf2869a47259002ff87d22`)
and removes only its stale CI-S20 baseline line. The four package feature
blobs (source, tests, README, rank-50 shard) match the previously reviewed
`d7078b28e47f30655aceb52b12c3bc9579d0001d` candidate. The obsolete
selector assumption was false: merged main still had affected-package clauses
for optional Java, Kotlin, and Dart build-tool conformance. A separate,
independently reviewed current-main selector commit
`b7873ce9a7664a465d55a38b1fe3702d1fdde798` applies the narrow
direct-path rule from old reviewed `7e3cde6e` while preserving the merged
OS/Forme impact-scope behavior. It adds the affected-port regression and
records the pre-PR full-plan lesson.

The private structural canonical-pair edge key replaces delimiter-joined
identity. Public APIs, package manifests, `BUILD`, and `BUILD_windows` are
unchanged. Scoped receipt and one backlog row are the only feature docs.

## Renewed local gates

Task-owned Temurin JDK 21.0.13.1+2 and Gradle 8.14.3 ran the package's Linux
`BUILD`: 10/10 L0 tests passed (log SHA-256
`ca3b32e0ab9f9f1aa3ca400f614d507068599ae6f6155f84645ac552ca39fb14`).
The tests cover both exact NUL collision insertion orders, reversed endpoints,
properties and weight isolation, independent removals, empty labels and NUL
self-loops. An independent nested-map pair model checks all 21 unordered pairs
from six labels and every step of 256 seeded 64-operation histories. The
explicit `GRAPH_EDGE_REPLAY_SEED=0x5eedbf00` run passed (log SHA-256
`462a70d87b556bfaaf6ae4144a69d73d5bdb90cac72d636b4e6dd9dc12053f94`).
Replacing only `Graph.java` in separate scratch with the exact current-main
blob made four new controls fail (mutant log SHA-256
`1761e39ac94f49c5a50bad303c33e799060a4dbb29a85f0489eaaa9761f3a799`).

The built `graph-0.1.0.jar` has SHA-256
`10f9839af4be5bfc1dbea9676b7c9cc2533eb8ea2b9e48d13d649b50d2799b1e`.
A separate consumer directory used only a copy of that JAR: `javac --release
21 -Xlint:all -Werror` compiled, then `java` checked both insertion orders,
reversed reads, property isolation and one-edge removal (consumer source
SHA-256 `161ca91ada6c4f42fbe580078b5d2887b110812fbd98929b5e93bab088b319c9`,
log SHA-256 `30a377cd4a80e7617413648a420f941835bab97bacb50819cf98cd018f0bcd11`).
The copied-JAR consumer did not use package source paths.

The compiled document shard CLI passed scoped and global `--check` after the
feature shard; CI-S20 found no new violation or stale graph baseline. The
repository boundary `sync-boundary --check` passed (log SHA-256
`7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`),
and the build-tool corpus is valid at 210 cases/328 validated files (log
SHA-256 `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
The unchanged `BUILD_windows` recipe was inspected for Java test-bootstrap
order; no native Windows command was executed.

The first normal validated Java-feature-only plan, before the selector fix,
discovered 6,537 packages/87 affected and incorrectly selected optional Java
and Kotlin build-tool conformance (plan log SHA-256
`c70df34b8d98b1252ba15b0b10d076ea91c43fb6ff7461b78b6e6c03d3cce831`).
This pre-PR finding held the feature. On disposable exact selector commit
`d84d512c8b9d5a07edfd126f8eecf48aec87fc41` (tree `cbff64c779cef4dc2b7d938ff2d33affe9fe0e38`),
the full Go cigates suite passed (log SHA-256
`a18bb363b1ebdc5858fff8ea4b580c0a8d4622ebf4e7bf95eb46edd27d8ee932`).
Its normal registry-self-change plan found 6,537/16 affected and selected all
33 special jobs once, as required when `ci-gates.json` changes (log/JSON
SHA-256 `feaaebd3a8f38dd6b7a3010f8af407d3264fb219768cd2f56060b1c335411d7e`/
`b12b155b147f8d5a5979f2e7ce97d73437eefb5e8a43c428ef3af8c708c2cd8a`).
On disposable feature commit `1c27d721a6868b52628bb15cf2a8cc9c8f2a38ec`
(tree `fb4b702fdf967f1090a580baabaf421ddddaa2c9`), normal feature-only
selection against that selector parent found 6,537/87 affected and zero of 33
special jobs, including optional Java/Kotlin/Dart and neutral conformance
(log/JSON SHA-256 `4fff29b1fa31241964ad7cfed33067258394cfd0053f5d32e18d03c93c9824f1`/
`63312521687914868554228366429e9a73745502c743b1b2ed47b72d9ffebba2`).
The normal combined-main plan from the same disposable feature commit against
`main@02d229d3` found 6,537 packages/111 affected across three changed
packages and selected all 33 special jobs because this release branch changes
the gate registry (log/JSON SHA-256
`adcf75d0910b6a89756a700bda0d614ebb22711f166458eb439033f145377ead`/
`b8726aea102a5dae09ae777daea2ebe6af3853b34f196ef852dd0dd6806cb70c`).
All three plans passed normal orphan validation. The disposable feature tree
has the same package source/tests and changed path set as this staged restack;
later receipt edits do not alter selector inputs. Affected packages are
build-plan closure, not a claim that all 111 BUILD commands were executed.

## Evidence limit and release state

Finite enumeration and seeded histories are bounded evidence, not proof for
all strings. Structural pair equality is the argument for arbitrary non-null
string components. No SAT/SMT solver run or concurrency proof is claimed.
Mutable property values remain shallow-copied; owner freezing and concurrent
graph verification are separate work. This receipt does not claim a public
package release, PR, hosted CI, or merge for this restack.

Independent correctness and security review passed at exact staged tree
`07b029ae433d457e4a391bafadb1c0efd7493851`. Warehouse upload and
release queue review remain pending.
