# Java ConcurrentGraph owner verification

## Source audit and restack

The owner candidate is based on reviewed iterator stack `663a67df4cf53cfdab18da172db767b9461eaaa3`. Live main was rechecked at `49609ddb118dcbf307b43a9433c5b88abe2f2fb7`; the path delta from `50799cef615b44a037ebcebabbf1b9ad852024d9` to that main is empty for the Java graph and owner-spec paths.

The owner branch ancestry included weighted ingress, shortest-path, minimum-spanning-forest, and finite-total changes not present on live main or the reviewed iterator stack. They are required because `ConcurrentGraph` delegates validation to `Graph`, invokes `ShortestPaths`, and invokes `MinimumSpanningForest`. The restack includes only the prerequisite delta from `17e2f50d11f` through `e451cd9a0fa`, followed by the owner-only delta from `e451cd9a0fa` through `1af70201f93`. Structural EdgeKey and lazy iterator support come from the reviewed stack. No unrelated ancestry is included.

## Owner contract and bounded validation

`ConcurrentGraph` uses one private monitor around access to its owned mutable `Graph`. A single owner method is atomic; multiple calls are not a transaction. Algorithms copy topology and property maps while holding the monitor, then compute from the detached graph. Input maps are copied before acquiring the monitor; `Number.doubleValue()` is evaluated outside the monitor. Property values are shallow references, so callers remain responsible for safe publication and concurrent access to mutable values inside those properties.

The package `BUILD` passed with Gradle 8.14.3 and Temurin JDK 21.0.13.1+2. It ran 7 ConcurrentGraph tests, 8 iterator tests, and 16 Graph tests. The concurrency tests include latch-controlled checks that blocked caller-map copying and `Number.doubleValue()` callbacks do not hold the owner monitor, detached snapshots and iterators, atomic invalid additions, and 40 bounded concurrent histories checked against a sequential state model with real-time ordering. A separate impossible-history negative control is rejected by that checker.

The deterministic byte-history test uses seed `0xC0FFEE` for 600 actions and compares the owner with an independent list/edge model after each action. Nodes are drawn from four names; weighted edges use `0.0`, `1.0`, or `Double.MAX_VALUE`. These histories and the concurrent checker are bounded evidence, not a general linearizability proof. No SAT or general proof claim is made.

The staged-JAR consumer passed. It copies `graph-0.1.0.jar` to task-owned scratch outside the checkout, compiles a separate Java 21 consumer, and verifies `ConcurrentGraph` and `Graph` were loaded from that staged JAR. It exercises snapshots, traversal, shortest path, minimum-spanning-forest results, and owner-level update/read behavior. The built source JAR SHA-256 was `cf871c39691c99b45a885f0cb7317a74f78f493dfbd10d61da10e98034ebc728`.

## Toolchain provenance and status

The Gradle 8.14.3 distribution SHA-256 from `services.gradle.org` was `bd71102213493060956ec229d946beee57158dbd89d0e62b91bca0fa2c5f3531`. Temurin JDK 21.0.13.1+2 was obtained from Adoptium release metadata; the archive SHA-256 was `bb8a93f9ae6e7a693b2b721e85dbeff26ae1a77447985a8d7afcdd9c7cf6222e`. `JAVA_HOME`, `GRADLE_USER_HOME`, and `TMPDIR` were task-owned `/dev/shm` paths.

Independent review is pending. This is local durable delivery only; no PR was opened under the current publication hold.
