---
category: Repo policy / workflow reminders
---

# A hand-named changelog shard fails the doc-shard filename grammar even when the package's own tests pass

PR #22613 added `03800-QUERY-EXAMPLES-ARE-RUN-BY-TESTS.md`. The package's tests passed,
but "Repo-wide metadata contracts" failed: a `CHANGELOG.d` shard must be named
`<five-digit rank>-<SLUG>-<eight lowercase hex>.md`, and the hand-written name had no
hex suffix.

Derive the name from the entry's first line, as `doc-shard.ts` does: the slug is
`docSlug` (ASCII letters and digits, upper-cased, hyphenated, at most 60 characters)
and the suffix is the first eight hex digits of SHA-256 of that line without its
newline (`headingDigest`). Before pushing, run `npm run check:doc-shards` in
`code/packages/typescript/human-language-data`, the command CI runs.
