# Java graph lazy traversal iterators verification

## Source and restack

This candidate is based on exact live main `50799cef615b44a037ebcebabbf1b9ad852024d9`. The structural edge-key prerequisite `4ac3604e2d05c04f34b7447dfcc7080afc5c5680` was not in main, so its minimal `Graph.java`, `GraphTest.java`, and changelog delta is included before the lazy iterator changes. The scoped Java graph and iterator spec paths had no intervening changes from the original `738e724a27f` base. No unrelated ancestry from the delivery branch is included.

`Graph` uses a canonical record key for undirected edge identity and edge-property lookup. The regression with endpoint pairs `("a\0b", "c")` and `("a", "b\0c")` checks independent edge properties and weights. The iterator implementation provides independent lazy BFS/DFS cursors, validates missing starts synchronously, returns each node before expanding it, preserves eager traversal order, and handles sequential removal of the current node or a cached candidate. No thread-safety guarantee is made.

## Validation

The package `BUILD` passed under Gradle 8.14.3 and Temurin JDK 21.0.13.1+2. It ran 8 lazy iterator tests and 6 Graph tests. The independent ordered-edge model checks all 75 undirected topologies on zero through three labels, all 210 root choices, and 420 BFS/DFS observations. The deterministic byte-history model checks 12 fixed seeds × 24 actions = 288 transitions; each history compares node order and traversal results after each action. These are bounded checks, not a proof over arbitrary graphs or mutation schedules. SAT is not applicable and no proof claim is made.

The staged-JAR consumer passed. It copies `graph-0.1.0.jar` to a task-owned scratch directory outside the checkout, compiles a separate Java 21 consumer against that copy, and verifies both `Graph` and `Traversals` were loaded from the staged JAR. It checks eager-order parity, deferred expansion, insertion order, cached-candidate removal, removed-start handling, and immediate missing-start errors. The built source JAR SHA-256 was `11732e1a8f0c5c2ae1643432a7cb574bdd27b91070a1f36d259c0225ddc8c48f`.

An old-source negative control replaced only `Graph.java` with its exact pre-EdgeKey version from `4ac3604e2d05c04f34b7447dfcc7080afc5c5680^`, then ran the Graph test suite with the new NUL regression. It failed as expected only at `nulInNodeNamesDoesNotAliasEdgeProperties` (`expected second to be first`, exit 1). The candidate `Graph.java` was restored and the full package BUILD passed afterward.

## Toolchain provenance and status

The Gradle 8.14.3 binary distribution checksum from `services.gradle.org` was `bd71102213493060956ec229d946beee57158dbd89d0e62b91bca0fa2c5f3531`. Temurin JDK 21.0.13.1+2 came from the Adoptium API release metadata; the archive SHA-256 was `bb8a93f9ae6e7a693b2b721e85dbeff26ae1a77447985a8d7afcdd9c7cf6222e`. Gradle user state, TMPDIR, JDK, and distribution were task-owned under `/dev/shm`.

Independent review is pending. No PR was opened under the current publication hold.
