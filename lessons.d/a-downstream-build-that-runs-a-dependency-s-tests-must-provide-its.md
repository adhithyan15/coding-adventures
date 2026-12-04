---
category: BUILD files & dependency management
---

# A downstream BUILD that runs a dependency's tests must provide its test helper paths

The neural-network BUILD runs the multi-directed-graph test suite as a separate
command. After that suite adopted `python/test-bootstrap`, the graph package's
own BUILD supplied the helper source directory, but the neural-network command
still ran from the graph directory without it. CI therefore failed while
collecting the graph tests, even though the graph package's own build passed.

Each caller that reruns another package's tests must provide the test suite's
direct helper paths in that command's environment and declare a local BUILD
dependency when the builder cannot infer the dependency from the caller's
package manifest. Keep the caller's own test command and the dependency's own
BUILD intact. On Windows, use that shell's semicolon-separated `PYTHONPATH` and
`set` syntax for the equivalent path.
