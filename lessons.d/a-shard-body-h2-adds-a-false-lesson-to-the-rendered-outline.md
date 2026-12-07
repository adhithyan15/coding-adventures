---
category: Testing & coverage
---

# A shard body H2 adds a false lesson to the rendered outline

The new Warrant lesson `a-direct-operation-example-must-match-its-warrant-contract-expectation-or-w0601.md` used three un-fenced `##` body headings. `lessons.py validate` reported no problems, but the repo-wide rendered-heading test counted 2347 lesson-level headings for 2344 shards. The validator does not check body heading levels, so its success did not establish that the aggregate outline was correct.

The renderer prefixes each body heading with one `#`; a shard body `##` therefore becomes a rendered `###`, which is reserved for lesson titles. The documented shard convention in `lessons.d/_meta.md` uses `###` for body subheadings, which renders as `####`. Change the source heading level to match that convention, keep the aggregate count test unchanged, and run both `lessons.py validate` and the full `test_lessons.py` suite.
