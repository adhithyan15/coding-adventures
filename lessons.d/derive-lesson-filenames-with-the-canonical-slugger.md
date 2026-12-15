---
category: CI & GitHub Actions
---

# Derive lesson filenames with the canonical slugger

Create shards with `python3 code/scripts/lessons.py new "Title" --category
"CI & GitHub Actions"`, replace its generated placeholder, then validate. Its
`slugify()` function strips markup, keeps the first twelve words, and caps the
slug at eighty characters. Run `python3 code/scripts/lessons.py validate`
before publishing.
