---
category: BUILD files & dependency management
---

# Every standalone Cargo lock must record new transitive path edges

The checked-pattern integration replaced `regex` with a normal path dependency
on `regex-engine` in `mosaic-package-manifest`. The main Rust workspace lock
was refreshed, but 25 independent Mosaic Cargo roots still had a lock graph
without the new transitive edge. The repository metadata gate reported 25 stale
locks among its 170 checked roots. Twenty-four locks needed the local
`regex-engine` package node as well as the dependency edge; the Engram smoke
root already had that package node through another path, but its
`mosaic-package-manifest` dependency list still needed updating.

No crates.io version changed. The smallest fix was `cargo update --workspace`
in each affected root, which refreshed the local path-package graph without
moving pinned third-party versions. The complete `cargo_lockfiles.py check`
then verified every root, including unaffected roots.

When a normal dependency edge changes, use `cargo_lockfiles.py roots` and the
full lock check to find every separate Cargo root whose path closure reaches
that package. Updating only the owning workspace lock misses standalone
consumers. Review lock diffs by package identity: expect the new local package
node where absent and the changed dependency edge, while preserving every
registry package version and checksum.
