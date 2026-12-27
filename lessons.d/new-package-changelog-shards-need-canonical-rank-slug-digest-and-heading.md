---
category: Repo policy / workflow reminders
---

# New package changelog shards need canonical rank, slug, digest, and heading

When adding the first entry to a package changelog, give it a positive five
digit rank, uppercase ASCII slug, and the first eight lowercase hex digits of
SHA-256 over the exact level-two Markdown heading. The filename digest and
heading must agree; a generic filename or level-one heading fails the
repository's canonical shard reader. Check the package shard with the
registered doc-shard join/check workflow when one exists; keep a source
shard even if that language has no registered CLI plan.
