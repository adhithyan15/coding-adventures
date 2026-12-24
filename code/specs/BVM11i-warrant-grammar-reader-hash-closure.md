# BVM11i — Warrant grammar reader hash closure (BVMS-45)

**Status:** proposed bounded cache-input correction for the native Warrant
grammar package. This proposal is separate from the CRC adopter and makes no
new verifier or evidence claim.

## 1. Problem

The `rust/warrant-grammar` v0 compatibility test reads every direct
`code/specs/*.warrant` document. It also scans the immediate directories under
`code/packages/rust` for `evidence.bindings`; for each binding it reads that
binding, its named Warrant document, and the checked-in generated Rust evidence
file. The binding validator constrains the document to
`code/specs/<package>.warrant` and the output to one `.rs` file directly under
`code/packages/rust/<package>/tests/generated/`.

Amendment (contracts, VER37 D18): the tests also read every contract
`code/specs/contracts/<c>/<c>.warrant`, the binding validator also accepts a
package's own contract, and the build tool hashes every `.warrant` under
`code/specs/contracts/`. Under that directory a misnamed, nested or symlinked
document is refused.

The package's current explicit repository-input list includes only a small
subset of those files. Its four registered Warrant grammar/profile/vector
trees are separately classified and hashed through the existing typed-tree
hasher. The repository selector also has a broader Warrant-document glob.
Selection by that glob does not add a file to the package hash: a new top-level
Warrant document can select the provider while leaving its cache hash
unchanged. The same omission applies to unregistered binding and generated
evidence files.

The audit measured 93 direct Warrant documents and 23 immediate Rust package
bindings with generated outputs on the inspected checkout. These are inventory
observations, not permanent counts.

## 2. Exact reader inventory

Keep the existing four typed provider trees unchanged:

- `code/grammars/warrant`
- `code/specs/fixtures/warrant-syntax-v1`
- `code/specs/fixtures/warrant-profile-algorithm-v1`
- `code/specs/fixtures/warrant-vectors-synthetic-v1`

In addition, discover the current working-tree files read by the existing v0
compatibility test on every provider hash:

1. Every direct regular `*.warrant` file in `code/specs`.
2. Every direct regular `evidence.bindings` file in an immediate legal package
   directory under `code/packages/rust`.
3. For each package with a binding, every direct regular `*.rs` file in its
   `tests/generated` directory. This intentionally hashes the bounded direct
   output directory as a conservative superset, without parsing a second copy
   of the Rust binding format.

Use the existing `HashPackageWithRepositoryInputsAndTrees` API and existing
file-frame encoding: the discovered files are sorted, deduplicated
repository-relative file inputs; the four paths above remain separately
registered tree inputs. Route this dynamic file group through the existing
bounded stable-content writer, retaining the same file frames and aggregate
hash format. Do not recursively hash `tests/generated`, hash the whole
`code/specs` tree, parse `evidence.bindings` again in Go, or add a new hash
format. The `warrant-grammar` package must continue to hash actual
working-tree input bytes only; it must not hash dependency hashes,
run-generated output, or a dependent package's computed hash.

Inventory discovery is fresh for each hash computation and uses bounded
directory reads of at most 256 entries per page. Reuse the existing typed-tree
hasher limits: at most 100,000 visited entries, 4,096 bytes per relative path,
32 MiB aggregate path bytes, 8 MiB per file and 128 MiB aggregate file bytes.
Check entry and path limits before retaining another path; check file size and
aggregate byte limits before streaming content through the existing bounded
writer. These limits exceed the measured inventory and align with the existing
typed-tree input policy. After hashing, repeat discovery and refuse the result
if membership or file metadata changed during the operation.

The inventory fails closed on directory-read errors, non-regular entries at a
consumed file location, symlink/reparse traversal, or a missing
`tests/generated` directory for a bound package. An immediate Rust package
directory with `evidence.bindings` must have a legal package name; do not skip
it because its name cannot form the required Warrant path. Do not silently skip
an unreadable or unrepresentable input.

## 3. Selection and ownership

Preserve the existing broad `.warrant` path-selection behavior. It predates
this correction and may serve other consumers; it is not evidence that every
selected Warrant path is read by v0 compatibility or included in this exact
hash inventory. In particular, nested fixture Warrant files may remain
selected by the existing broad route while staying outside the discovered
reader set.

Add structural selection for the actual reader shapes: direct Warrant
documents in `code/specs`, immediate Rust-package `evidence.bindings` files,
and direct `tests/generated/*.rs` outputs beneath legal Rust package names.
The output selector is deliberately structural for all legal package names,
even where the binding has just been removed; the hash inventory includes
generated outputs only while their package has a binding. Match deleted paths
and the last removed binding structurally, so selection does not depend on the
path still existing. Keep the current provider-tree and CRC-table routes
separate. BVMS-43's exact `crc16_singletons.tfv` provider source and embedded
protocol copy remain explicit inputs; they are not absorbed into a wildcard
or this dynamic reader inventory.

This adds no reverse package dependency. The existing graph direction remains
`rust/warrant-grammar` to `rust/board-vm-protocol`; provider source/input changes
select dependents through the normal closure, and the resolved graph remains
acyclic.

## 4. Required regression evidence

Use the actual repository-input selector, full package discovery/resolution,
and the real provider package hash dispatcher. A temporary repository fixture
must establish all of the following:

- Adding, removing, renaming, or changing a direct top-level `.warrant` changes
  the provider hash; a nested Warrant file remains outside this reader set
  even if a separate broad selector route selects it.
- Adding, removing, renaming, or changing an immediate package's
  `evidence.bindings` changes the provider hash and selects the provider,
  including removal of the last binding.
- Adding, removing, renaming, or changing a direct generated `.rs` file in a
  bound package changes the provider hash and selects the provider. A nested
  generated file and a non-`.rs` sibling do not enter this reader inventory.
- A change outside these reader paths, the pre-existing exact direct-input
  list, and the four registered provider trees does not enter this provider
  input hash.
- Symlink/reparse, traversal, missing-directory, and inventory-limit failures
  refuse hashing rather than silently producing a partial inventory.
- A deterministic file-growth control proves that the dynamic file budget
  bounds bytes actually read and refuses growth after discovery; pre-stat or
  post-scan metadata checks alone are insufficient.
- The direct-file inventory and the four tree inputs are disjoint, sorted and
  deduplicated; the measured inventory is reported rather than pinned as a
  constant.
- The real provider hash changes when a discovered input is added, removed or
  edited, and that provider hash change affects `rust/board-vm-protocol` through
  the actual `HashDeps` path. A fabricated provider hash alone is insufficient.

The tests must bind the input selector to structural path shapes, including
paths that have just been removed, and bind hash assertions to the actual
discovery and package-hash code. A static allowlist test without actual
add/remove/content hash effects does not satisfy this proposal.

## 5. Evidence boundary

This is a bounded source-input and cache-invalidation correction for files the
existing compatibility test reads. It does not claim that every globally
selected Warrant path is hashed, that arbitrary Warrant consumers are covered,
or that all generated artifacts are correct. It changes no Warrant grammar,
generator output, fixture data, evidence semantics, public export, CRC result,
or adoption status. The four provider trees and BVMS-43 table pairs remain
separately described inputs.

## References

- [BVM11](BVM11-board-vm-ver-adoption-roadmap.md) §§1.1 and 3.1 describe the
  adopter and its evidence boundary.
- [BVM11f](BVM11f-board-vm-protocol-provider-closure.md) defines the provider
  edge and four typed trees; this proposal closes a separate source-file
  inventory gap.
- [VER04r](VER04r-warrant-corpus-v2.md) §1 defines the distinct Warrant
  document and corpus-profile versions.
