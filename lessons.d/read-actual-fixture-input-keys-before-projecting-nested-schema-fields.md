---
category: Repo policy / workflow reminders
---

# Read actual fixture input keys before projecting nested schema fields

An implementation proof guessed an input.source_collection object in an existing
source-collection fixture. The actual schema uses input.operation plus
input.options. The script stopped with KeyError after the narrow Go helper,
source boundary and package-script updates, before writing the fixture or
planning/applying synchronization. Its partial working state was retained.

Read the observed keys before selecting nested fields. Resume only the remaining
steps after verifying each completed edit against its original baseline and
reviewed delta; do not blindly replay a partially completed mutation sequence.
Keep the failed wrapper separate from the genuine earlier selection regression
red and from later successful synchronization evidence.
