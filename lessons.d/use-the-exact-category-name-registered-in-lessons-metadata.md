---
category: Rust
---

# Use the exact category name registered in lessons metadata

While recording a failed test assertion, I called `lessons.py new` with
`--category Testing`. The command rejected it because the registered category
is `Testing & coverage`. Read `lessons.d/_meta.md` or the tool's accepted
category list and copy the exact name before creating a shard.
