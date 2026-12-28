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
the scoped lock projection. Target-specific dependency tables are included
without evaluating the host. Both `build-dependencies` and
`build_dependencies` are recognized.

Edges sort by package, role, target, key, and resolved identity. The JSON uses
sorted keys and a final newline and contains no absolute paths, timestamps, or
machine-specific values. `--check` compares the current source-derived
receipt and reports the first differing field or edge. An unsupported or
ambiguous edge is an error rather than an omission.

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
target-specific build dependency appears. A control adding an explicit
version to a matching path must update only the missing-version finding; the
live F8 classification remains failing for a shipping edge.

Two output locations generated from the same fixture must be byte-identical.
The real `--check` replay command is:

```sh
python3 -B code/scripts/rust_dependency_closure_receipt.py --check
```

The mutation suite is:

```sh
python3 -B -m unittest code/scripts/tests/test_rust_dependency_closure_receipt.py
```
