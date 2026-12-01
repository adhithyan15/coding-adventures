---
category: Cross-platform & Windows BUILD_windows
---

# Synthetic Windows build graphs must keep package paths on the checkout root drive

The historical-web Kiln fixture tests put most synthetic packages below the real
checkout, then placed a Twig package under `t.TempDir()`. On Windows CI the checkout
is on `D:` and `%TEMP%` is on `C:`; `filepath.Rel` cannot form a relative path across
those drives, so both graph tests failed before checking their expected inputs.

Build a complete synthetic package tree under one `t.TempDir()` root and pass that
same root to the graph builder. Keep any cross-language fixtures and synthetic
Cargo manifests beneath it. When a test needs the real checkout for repository input
hashing, keep that hashing assertion separate from the synthetic graph root. A Linux
run cannot reproduce this Windows drive split, so avoid mixing real checkout paths
with temporary package paths even when the test passes locally.
