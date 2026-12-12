# BVM11f — Native CRC provider closure (BVMS-40)

**Status:** proposed build-graph and input-routing correction for BVM11
`BVM-VER-01`. The spec does not change the CRC contract or its evidence.

## 1. Problem

The Rust `board-vm-protocol` `BUILD` and `BUILD_windows` run
`cargo run --locked -p coding_adventures_warrant_grammar --example gen_evidence
-- --check board-vm-protocol`. The real build-tool graph at 6,200 packages has
no dependencies for `rust/board-vm-protocol` on Linux, macOS, or Windows; its
dev dependencies are `rust/sha256`, `rust/test-bootstrap`, and `rust/zeroize`.
The BUILD command invokes the Warrant generator, but the package graph does not
declare that provider. `# needs-toolchain: python` only makes Python available
for the other commands in the BUILD files; it does not declare a build-tool
package dependency.

The existing `rust/board-vm-protocol` repository-input row registers the BVM09
fixture, BVM11 Warrant inputs, generated harness and runner scripts. It lists
the four current files under `code/specs/fixtures/board-vm-crc16-v1` separately
as file inputs. The generator resolves vector-table paths below
`code/specs/fixtures`; the CRC fixture directory is therefore a consumed input
tree. An edit, addition, or removal anywhere below that directory must select
and change the consumer's input hash.

## 2. Required package graph

Both `code/packages/rust/board-vm-protocol/BUILD` and `BUILD_windows` must
declare `rust/warrant-grammar` with the existing `# build-tool: deps=...`
metadata. Preserve each front's existing commands and toolchain requirements.
The edge must resolve on every platform and make a change to the provider
select `rust/board-vm-protocol` through the normal dependent closure. The
resolved graph must remain acyclic. Cargo metadata or a toolchain annotation
does not substitute for this build-tool edge.

`rust/warrant-grammar` remains the owner of its own source and external Warrant
input trees, including `code/grammars/warrant` and its registered Warrant
grammar fixtures. On the current base, its repository-input row lists those
directories as paths but has no `treePaths` classification or package-hash
dispatch through the typed-tree hasher. A path-only registry row does not
recursively hash the directory. The implementation must route the provider
through the existing `HashPackageWithRepositoryInputsAndTrees` mechanism and
classify its recursive inputs as trees, coordinating the same generic
provider-tree change already qualified on the parser branch. Its provider tree
set is the exact four-path set: `code/grammars/warrant`,
`code/specs/fixtures/warrant-syntax-v1`,
`code/specs/fixtures/warrant-profile-algorithm-v1`, and
`code/specs/fixtures/warrant-vectors-synthetic-v1`. Do not add a second
tree-hash mechanism or broaden this set.

The provider's corrected tree hashes belong to the `rust/warrant-grammar`
package hash; the protocol consumer receives them through the declared
provider edge and its dependency-hash closure. Do not duplicate those provider
trees as protocol-owned direct inputs.

## 3. Required direct fixture input

Register exactly `code/specs/fixtures/board-vm-crc16-v1` as a recursive tree
input for `rust/board-vm-protocol`, using the build tool's existing typed
`treePaths` and `HashPackageWithRepositoryInputsAndTrees` mechanism. The tree
registration replaces the four current exact file entries beneath that
directory; do not hash the same fixture files both as individual file inputs
and as part of the tree. The corpus/reference pair under
`code/fixtures/board-vm/protocol/v1`, the Warrant source and binding, generated
in-package evidence, BUILD fronts, and runner/mutation helpers remain their
current exact direct inputs.

The consumer's path matcher must recognize the registered fixture directory
itself and every slash-delimited descendant, including an added nested file or
a deletion, while refusing a lookalike sibling path. The build-tool registry
must publish the tree classification as well as the path so package hashing
uses the same recursive input boundary as change selection. Keep file and tree
inputs distinct; do not infer tree kind from the current filesystem entry.
Commands that execute code from this newly recursive tree must leave its
contents unchanged. In particular, both protocol BUILD fronts must run
`test_generate.py` with Python bytecode writing disabled (`-B`): that test
loads its sibling `generate.py`, and normal Python execution otherwise creates
`__pycache__/generate.*.pyc` inside the hashed tree. The standalone generator's
`--check` remains read-only.

## 4. Required regression evidence

The build-tool tests must use full repository discovery and dependency
resolution to establish the actual provider edge, normal selection closure,
and absence of a cycle. They must also assert both BUILD fronts retain the
provider dependency.

The input-selection regression must prove that the current BVM09 direct files
still select `rust/board-vm-protocol`; the CRC fixture directory and nested
descendants select it; and neighboring lookalike paths do not. Preserve
language filtering and keep unrelated Rust packages unselected unless they are
actual prerequisites.

The hash regression must use the real resolved graph and prove both stages of
the provider closure: editing a nested file under a registered Warrant grammar
provider tree changes the actual `rust/warrant-grammar` package hash, and that
updated provider hash changes the protocol package's `HashDeps` result. A
synthetic provider-hash change alone is insufficient. Separately, prove that
changing or adding content under the registered CRC fixture tree changes the
protocol input hash, while a path outside that tree is not absorbed. These
checks use the existing generic provider-tree hashing support; they must not
add another hash format or registry mechanism. Also execute the fixture test
command against a temporary copy of the tree and assert its file inventory and
package hash are unchanged; this pins the no-bytecode BUILD invocation on the
host performing the regression.

## 5. Evidence boundary

This is build dependency, change-selection, and cache-invalidation work only.
It does not change `warrant-grammar` generator semantics, the Warrant source or
CRC model, corpus bytes, table labels, generated manifest semantics, public
exports, subject-call evidence, or the BVM11 `BVM-VER-01` acceptance claim. It
does not extend the CRC domain or make a package-level VER report. A green
provider-closure regression shows only that the declared generator and its
registered inputs cannot go stale without selecting and rehashing the
consumer.

## References

- [BVM01](BVM01-board-vm-protocol.md) defines the protocol CRC contract.
- [BVM09](BVM09-board-vm-protocol-conformance-corpus.md) defines the independent
  protocol fixture and its existing Rust consumer.
- [BVM11](BVM11-board-vm-ver-adoption-roadmap.md) §3 and §3.1 define the native
  CRC adopter whose build closure this proposal completes.
