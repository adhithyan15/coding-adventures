---
category: Workspace & package metadata
---

# A sparse Go build-tool checkout must materialize every local replacement

The build-tool module imports local Go modules through `replace` directives.
Materializing just the directly imported packages is insufficient because
those replacements have their own local replacements. Enumerate every local
replacement in the tool's `go.mod`, add the exact package directories to the
sparse checkout, and run the selected Go tests only after the full declared
replacement set exists. The first focused run reports missing package paths
before any assertions execute, so it is a setup failure rather than a test
result.
