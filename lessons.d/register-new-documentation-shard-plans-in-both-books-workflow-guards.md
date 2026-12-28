---
category: CI & GitHub Actions
---

# Register new documentation shard plans in both Books workflow guards

The `iir-to-llvm` changelog migrated byte for byte to shards. The doc-shard
renderer accepted them, but three tests failed because the Books workflow
had no entries protecting the newly registered history.

When adding a path to `DOC_SHARD_PLANS`, register its append-only shard glob
and its monolith in the Books workflow's trackedness list. Keep the shell
continuation on the monolith line. Ignore the generated aggregate locally
and run `tests/doc-shard.test.ts` as well as the renderer check.
