### Shard the products, landing-page and blog changelogs

- `code/sites/products/CHANGELOG.md`, `code/sites/landing-page/CHANGELOG.md` and `code/sites/blog/CHANGELOG.md` are now generated, gitignored aggregates of `CHANGELOG.d/` shards, so content PRs add one new file instead of editing a shared one. Products and blog use bullet entries (57 and 7), landing-page uses `###` sections (7). Spec: `code/specs/site-changelog-sharding.md`, including the reader search (no committed file references any of the three paths).
- Three `DOC_SHARD_PLANS` rows, the matching `doc_shard_globs` / `tracked_doc_monoliths` entries in `human-languages-books.yml` and `.gitignore` lines. Round trip verified byte for byte.
