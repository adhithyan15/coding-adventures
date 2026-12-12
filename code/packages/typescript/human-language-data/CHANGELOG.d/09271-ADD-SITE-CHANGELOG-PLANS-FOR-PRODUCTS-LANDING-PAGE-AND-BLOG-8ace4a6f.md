### Add site changelog plans for products, landing-page and blog

- `DOC_SHARD_PLANS` gains `code/sites/products/CHANGELOG.md` (bullet), `code/sites/landing-page/CHANGELOG.md` (level 3) and `code/sites/blog/CHANGELOG.md` (bullet), all newest-first.
- The real-document floor test takes an explicit per-path override (`SMALL_DOCUMENT_FLOORS`, 5) for the two seven-entry documents, rather than lowering `MIN_SHARDABLE_ENTRIES` for every plan.
