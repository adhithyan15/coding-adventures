---
category: BUILD files & dependency management
---

# Go test-result caching ignores inputs outside the package root

Go 1.26.1 records test-time `open` and `stat` inputs, but its test-result cache
only hashes those inputs when they are inside the test package's `Package.Root`.
A repository integration test can use `os.ReadFile` on a sibling BUILD file and
still receive a cached success after that file changes.

We verified this in `code/programs/go/build-tool` with
`TestGoRiscvPipelineBuildFrontsRunExternalReplays`: after removing one required
replay line from `code/packages/go/riscv-simulator/BUILD_windows`, the default
cacheable command returned `(cached)` and passed. The same command with
`-count=1` executed the test and failed on the missing line; restoring the BUILD
file made the fresh run pass again.

When a Go test command covers repository inputs outside its module root, keep
the full package/test inventory and use `-count=1` for test-result freshness.
This disables successful test-result reuse while retaining compiler caching.
Don't treat `os.ReadFile` or a cached `ok` as proof that Go tracked a sibling
repository file.
