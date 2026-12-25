---
category: Testing & coverage
---

# Discover a cached compiler and its package context before a red run

A delivery assumed its older build-cache directory still contained node_modules, then invoked a package-relative compiler from the repository root. The cache assertion and loader error were setup failures, not the intended missing-export control. Discover retained compiler paths, verify exact pinned tool versions, run from the package context and require the actual TypeScript missing-export diagnostic before recording expected-red. Stop dependent steps after setup failure.
