# VER31 Rust simulator dependency-closure receipt

## Purpose and boundary

This receipt makes the current local dependency graph for the Manchester Baby
and EDSAC Rust reference lanes reviewable. It records repository evidence only.
It does not change Cargo constraints, crate names, release gates, workflows,
tags, registry state, or owner decisions, and it does not approve publication.

The seven manifest nodes are `edsac-gatelevel`,
`manchester-baby-gatelevel`, `arithmetic`, `logic-gates`, `transistors`,
`edsac-simulator`, and `manchester-baby-simulator`. The two gate-level crates
are roots; the four functional/foundation crates and the transistor leaf are
included through their current local graph. The three dev-only support crates
are recorded as resolved edge targets, not traversed as closure nodes.

## Receipt contract

The generator reads the seven exact `Cargo.toml` byte streams, workspace
`Cargo.lock`, and `cargo metadata --locked --offline --no-deps
--format-version 1`. It also calls the current `release_gate.py`
`cargo_has_runtime_deps` helper for each node. It does not build packages or
query a registry.

Each package entry records its repository-relative manifest path, manifest
SHA-256, declared name/version, matching local lock identity, and that lock
entry's sorted direct dependency strings. Each dependency edge records its
manifest role (`normal`, `build`, or `dev`), target condition if any, manifest
key, rename/package identity, optionality, source kind, sibling path when
present, and whether a version requirement was explicitly declared. A null
requirement and `version_requirement_explicit: false` are the recorded absence
for a path edge; Cargo metadata's normalized `*` is not treated as explicit
version evidence. Resolved package name/version and repository-relative
manifest path come from Cargo metadata and are cross-checked against TOML and
the scoped lock projection. For each parent, the distinct resolved direct
dependency identities in the role-aware metadata edges must equal the exact
identity set decoded from that parent's Cargo.lock dependency list. Lockfile
edges flatten normal, build, and dev roles, so identical package identities
across roles count once in this comparison while their separate roles remain
in the receipt. Target-specific dependency tables are included without
evaluating the host. Both `build-dependencies` and `build_dependencies` are
recognized.

Starting at the two gate-level roots, the checker follows every normal and
build edge. The resulting shipping-node list must exactly match the reached
set, and each shipping target must be among the seven audited manifest
entries. Dev-only targets are listed separately as endpoints and do not
expand the shipping closure. An audited manifest that is not shipping-reachable
must be accounted for as a dev-only endpoint; this currently includes the
Manchester Baby simulator.

Edges sort by role, target, manifest key, and package name. The JSON uses
sorted keys and a final newline and contains no absolute paths, timestamps, or
machine-specific values. `--check` compares the current source-derived
receipt and reports the first differing field or edge, then requires exact
canonical JSON bytes. Duplicate JSON keys are rejected. The fixed output/read
path must remain inside the repository and contain no symlinked path
component at the time of I/O; generation writes only that receipt using an
atomic same-directory replacement, leaving the old bytes intact if writing
fails before replacement. An unsupported or ambiguous edge is an error rather
than an omission.

## Expected current classification

The normal graph contains seven path edges and the build graph contains zero.
There are seven direct dev-only edges: `manchester-baby-gatelevel` to
`manchester-baby-simulator`, plus `arithmetic` and `logic-gates` to each of
`test-bootstrap`, `sha256`, and `capability-runtime-conformance`. The remaining
functional/transistor nodes declare no dependencies. All seven nodes are
version `0.1.0` except `logic-gates` at `0.2.0`; every current normal edge is
an unversioned sibling path.

The live F8 helper classifies normal and build edges as shipping dependencies,
including local paths. It currently reports F8 failure for both gate-level
crates, `arithmetic`, and `logic-gates`; `transistors` and both functional
simulator leaves have no shipping edge. F8b remains `not-run`: no real crate
archive was inspected by this receipt. These findings do not establish
registry readiness. The existing functional BUILD calls to
`rust_package_artifact_smoke.py` remain separate archive/consumer evidence.

## Drift controls

Small isolated fixtures must show field-specific failures when Baby's
simulator edge changes from dev to normal while the lock dependency list stays
the same, a sibling path points to the wrong package, a metadata-resolved
version drifts, an edge omits role/path/requirement-presence data, or a
target-specific build dependency appears. A parent lock entry missing a
resolved direct edge or containing an extra edge must fail, and an undeclared
shipping node must be rejected. A symlinked output path and duplicate-key
receipt must also fail safely. A write failure before atomic replacement must
preserve the old receipt, and replacing a hard-linked destination must leave
the other link's bytes unchanged. A control adding an explicit
version to a matching path must update only the missing-version finding; the
live F8 classification remains failing for a shipping edge.

Two output locations generated from the same fixture must be byte-identical.
The real `--check` replay command is:

```sh
python3 -B code/scripts/rust_dependency_closure_receipt.py --check
```

The mutation suite is:

```sh
python3 -B code/scripts/tests/test_rust_dependency_closure_receipt.py
```
