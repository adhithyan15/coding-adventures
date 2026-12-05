---
category: CI & GitHub Actions
---

# Lesson metadata changes require regenerated modality hashes and canonical changelog shard identities

PR #20917 failed two CI checks before native compilation: Punjabi script-pace
frontmatter changed a lesson source hash without refreshing its modality owner,
and nine new human-language-data changelog shards used level-1 headings and
filenames without the required heading digest.

Regenerate modality owners through `npm run generate:modality`. Preserve the
canonical source hash even when lesson prose and delivery classification stay
the same. Build each changelog filename with `docSlug`, `headingDigest`, and
`docShardFilename` from the existing document sharder, using the document's
configured level-3 heading. Do not loosen either validator.

Before pushing curriculum metadata or changelog edits, run `check:modality`,
`check:doc-shards`, and the remaining workflow source checks, not only focused
unit tests and the TypeScript build. CI never reached native validation on
this failed attempt; its absence is not evidence that native compilation passed.
