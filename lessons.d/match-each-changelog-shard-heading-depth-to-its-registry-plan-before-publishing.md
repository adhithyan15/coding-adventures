---
category: Repo policy / workflow reminders
---

# Match each changelog shard heading depth to its registry plan before publishing

Three medical-reader root changelog entries used level-2 headings copied from another document. The root registry splits entries at level 3 below the level-2 Unreleased heading, so the repository document-shard check failed even though filenames and ordinary Markdown checks passed.

Read the exact DOC_SHARD_PLANS headingLevel for the destination, not a nearby changelog example. Correct only the three heading prefixes and run the real repository sharder check. Neither scientific artifacts nor their captured bytes need to change for a documentation-only correction.
