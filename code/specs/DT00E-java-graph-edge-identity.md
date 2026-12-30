# DT00E — Java graph edge identity for arbitrary string labels

This release restack starts from `main@550e1005e859183978cffd09cc466b5357feb2a3`.
Its ordinary Java `Graph.java` blob is `82f78fdb8106f3df601e4d6a632bbbaec8fd4972`;
the independently reviewed structural fix is
`Graph.java@3f8e8a27c1b7f82c1bd380e7542117f29c42fc23` in the older queued
warehouse release `3f035be8a34b8c36f61a5730fa3c6e6ea9dc29ed`.
The older release remains a separate immutable queue item. This new branch
requires current-main migration, renewed exact-tree gates and independent
review before warehouse publication. It makes no PR or hosted-CI claim.

## Defect and contract

The undirected Java `Graph` stores symmetric adjacency entries but currently
keys its edge-property bag and `edges()` deduplication set with a NUL-delimited
string. Canonical endpoint pairs `("a", "b\0c")` and `("a\0b", "c")` both
produce `"a\0b\0c"`. Both are valid, distinct edges with non-null labels,
so the property bags must stay independent and `edges()` must return both
regardless of insertion order. A NUL is an ordinary character in a node
label; the fix must also
preserve empty labels, reversed endpoints, and self-loops.

Replace only the private edge identity with a structural pair of the two
canonical endpoints, ordered by `String.compareTo`. Use it consistently for
property lookup/merge/removal and undirected `edges()` deduplication. Do not
change public signatures, node/edge insertion order, traversal behavior,
edge weights, error behavior, or `BUILD`/`BUILD_windows`. The structural key
must not be a string serialization whose separator can occur in a label.

## Verification

First reproduce the collision with the two exact pairs in both insertion
orders. Assert two returned edges, their weights, isolated properties and
mutations, and independent removal of either edge or an incident node. Check
reversed endpoint reads and self-loops containing NUL. An independent test
model stores canonical pairs in nested maps keyed by the two strings, without
calling the production key helper or concatenating labels. Enumerate all
unordered pairs from a fixed small label alphabet containing empty and NUL
strings; compare edge count, membership, weights, and properties after
insertions and removals. Run fixed-seed replayable add/remove/property
histories over that alphabet and check the model after each step. Execute a
test-local delimiter-key negative control against the exact collision and
require it to lose an edge or alias a property; this confirms the regression
checks reject the old identity rule.

Run the Java 21 package `BUILD` and a strict external consumer compiled and
run against the built JAR without using the package source tree. The consumer
must exercise both colliding edges and property isolation. Check the normal
full-tree Go build-tool plan with validation enabled; distinguish a selected
package from a command actually executed, and distinguish Linux execution
from Windows recipe inspection. Review the exact staged tree and published
commit range for credentials before a warehouse push.

## Evidence limit and follow-up

Finite enumeration and seeded histories are bounded tests, not proof over all
Java strings. Structural pair equality supplies the argument for arbitrary
string components; no SAT concurrency or string-injectivity proof is claimed.
The existing mutable property values are shallow-copied by graph accessors;
deep-copy ownership and a future concurrent Java graph wrapper are separate
work and are not changed here.
