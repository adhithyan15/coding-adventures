# Java graph structural edge identity — current-main receipt

## Source and scope

This bounded fix starts from `origin/main@c3c4fca6127dd06b8fed483cb151d3383fb12446`
with `Graph.java` blob `82f78fdb8106f3df601e4d6a632bbbaec8fd4972`.
DT00E was independently reviewed and committed first at
`0e4bcd7dfcb993f10a00b12940ae7e833a6cc225`; the byte-exact Java graph
changelog migration was independently reviewed and committed separately at
`ced964fccc67797f4d01dcafbd9016dad77ad448`. The old/rendered changelog
SHA-256 is `6ea48da8b7234592d1164013a2539d982bdabe6fdcbf2869a47259002ff87d22`.
The separately reviewed optional build-tool selector transplant is
`7e3cde6e1dc06968075851989e4bc4d2e19a0b27`; its four file blobs match
`warehouse/optional-build-tool-gates-main@672ebd9760e71a243b7311ac0d14b1dbbf498623`.
The feature changes only the private edge identity, package tests, README,
one new changelog shard, and scoped receipt/backlog. Public Graph/Traversal
APIs, sequential behavior outside edge-key collisions, Gradle manifests,
`BUILD`, and `BUILD_windows` are unchanged.

## Local verification

Task-owned Temurin JDK 21.0.13.1+2 and Gradle 8.14.3 ran the Java graph
package's Linux `BUILD` to completion: 10/10 L0 tests passed (log SHA-256
`88b269640810d3fd08148416ba2f18bfcd9e7b1da3e47943c2fef165090e85f4`).
The exact collision regression covers both insertion orders of `("a", "b\0c")`
and `("a\0b", "c")`, reversed endpoint access, property and weight isolation,
edge and incident-node deletion, empty labels, and NUL self-loops. A separate
nested-map pair model, which does not use the production key or a serialized
delimiter, checked all 21 unordered pairs from six labels and checked every
step of 256 seeded 64-operation histories. `GRAPH_EDGE_REPLAY_SEED=0x5eedbf00`
passed an explicit one-history replay (log SHA-256
`354633ecf307cea2f62aa0d6f6d5389fd7b6f36b6d8c10468d0d07edb4e7a74f`).
Compiling the original main `Graph.java` in separate scratch against the new
tests exited 1 and failed four collision/model/fuzz controls, including replay
seed 1592639215 at step 12, operation 4 (mutant log SHA-256
`cdc2c3a5d9bd2cd534ae0634e5733ecce3a37a7acbaff2f456e5ce08fef8a792`).

The task-owned Gradle `jar` task built `graph-0.1.0.jar` (SHA-256
`c7301b6414587b33d8222bfcbd00e6a85f0e5d67b4266c6d9f7c825ef1cd0cee`).
From a separate directory using only a copy of that JAR, JDK 21 `javac
--release 21 -Xlint:all -Werror` compiled an external consumer, then `java`
ran both collision insertion orders, property isolation, and independent
removal successfully (consumer source SHA-256
`ae524c4b1842e831984ff4cb4e3dc23b3672944c7dd4bde63ddf2180c9bb3620`).
No package source directory was on that consumer's classpath.

The compiled repository `doc-shard-cli --check` passed scoped and global
checks after the new shard; no repeated shard rank was found and the local
rendered `CHANGELOG.md` remains ignored. `sync-boundary --check` passed and
the build-tool corpus reported `status=valid`, 210 cases, 328 validated files.
The unchanged Windows recipe was inspected for `java/test-bootstrap` order;
no native Windows command was run. A normal full-tree Go build-tool selector
plan on the Java feature before the selector transplant found 6,536 packages,
90 affected packages through shared `java/test-bootstrap` closure, and
erroneously selected optional Java and Kotlin build-tool conformance jobs
despite no optional-port source edit. That pre-push finding caused the separate
selector transplant. Its registry self-change positive-control plan had
6,536 discovered/16 affected packages and selected all 33 special jobs, as
expected when `ci-gates.json` itself changes (plan SHA-256
`04d6f1e3ff5401534775811b05653b851388dd79cd973a9dcb7e369ff89365ff`).
The corrected Java-feature-only full plan was run with normal validation on
disposable commit `8137c3874856e1fd2d238a72dac79e44bb34a616` (tree
`044b88e4b12bffd033053d8afa7b286338972e08`), diff-base selector commit
`7e3cde6e1dc06968075851989e4bc4d2e19a0b27`. It discovered 6,536
packages and marked 87 affected through dependency closure for six changed
feature paths, but all 33 special jobs were false, including optional
Java/Kotlin/Dart and neutral build-tool conformance (plan SHA-256
`e55116a4139d2cc157eddc4a379550f4970bfdd3fe7de22e91eb330749ed64b1`).
The plan reported Java and Kotlin toolchains needed for the affected package
set; this is not a claim that all 87 BUILD commands were executed. Only the
Java graph package BUILD was run locally. The plan tree differs from the
final staged tree only by this receipt's plan account. Independent correctness
and security review passed at exact staged tree
`2f686cdcccdfcc2b24c4448d42fc91a492781da2`. Remote upload and CI-S19
history scan remain pending.

## Evidence limits and delivery

The finite enumeration and 16,384 seeded history operations are bounded
evidence, not exhaustive proof over all strings. Structural record equality
provides the arbitrary non-null string-pair identity argument. No SAT/SMT
solver run or concurrency proof is claimed. Graph property maps are copied
shallowly; ownership of mutable values in a future `ConcurrentGraph` is a
separate follow-up. No public package release, PR, hosted CI, or merge is
claimed for this warehouse branch.

At 2026-12-29 06:48:31 UTC, the coordinator's read-only PR scan found 25 open
PRs and none on data-structure/graph/heap/hash/collection branches; the prior
graph PRs #20222, #23793, #23913, #23935 and #23961 reported merged. There
was no actionable previously opened data-structure PR to update in this pass.
