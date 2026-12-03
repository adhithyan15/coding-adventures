---
category: Cross-platform & Windows BUILD_windows
---

# Synthetic package fixtures must initialize every registered platform build front

A cache-plan fixture registered the real Rust IR `BUILD_windows` path as an input, then filled the missing file with a generic placeholder. Windows discovery correctly preferred that file over the fixture's valid `BUILD`, so the dependency annotation disappeared and the executor attempted to run the placeholder as a command. Linux tests passed because they selected only `BUILD`.

When a synthetic repository registers a platform build file, create a valid recipe for that platform with the same required dependency metadata and a harmless host-supported command. Test the explicitly selected Windows front and its dependency edge, in addition to relying on CI to execute the platform-specific plan test. Never let a hash-input stub double as a discovered build recipe.
