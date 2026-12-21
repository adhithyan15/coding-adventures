---
category: Repo policy / workflow reminders
---

# Read the configured changelog split level before creating a shard

A new root changelog used a level-two entry and the correct heading-digest
helper, but the root plan splits entries at level three. Full shard validation
rejected it before the remaining documentation stages; runtime controls and
source coverage had already passed. The initial shard bytes remain preserved.

Read the selected document plan before choosing a heading level. Use the actual
entry heading for both section parsing and its filename digest, then normally
rename the tracked shard and rerun full documentation validation. A valid name
and digest do not establish the required structural heading level, and a docs
repair is not a new semantic regression red.
