---
category: CI & GitHub Actions
---

# Keep lesson titles within the slug contract

The repository validator derives each lesson filename from its title and rejects a title whose generated slug differs from the checked-in filename. A long title can be truncated at the slug length limit, leaving the full filename invalid.

When adding a lesson, use `python3 code/scripts/lessons.py new "A concise claim" --category "CI & GitHub Actions"` so the repository generates the filename. Keep the title concise enough for the full generated slug, then validate with `python3 code/scripts/lessons.py validate`. For existing shards, either retitle to a concise claim and rename to the generated slug, or preserve the title and use the validator-generated slug exactly.
