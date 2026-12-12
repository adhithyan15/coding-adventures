---
category: Workspace & package metadata
---

# Derive documentation shard filenames from the raw heading with the repository utility

I named a new changelog shard by copying the rank and composing a readable
filename, but left off the required eight-hex heading digest. CI's document
shard rebuild rejected the file before it could validate the content. The
correct name was generated with the repository's `docShardFilename`,
`docSlug`, and `headingDigest` helpers using the raw Markdown heading as the
digest input.

For future sharded-document entries, keep the existing rank sequence and use
the official filename helper on the exact heading line, including its `#`
prefix. Then run `npm run check:doc-shards` before committing. Do not invent a
slug or digest from the body text or a simplified title.
