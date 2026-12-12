---
category: Repo policy / workflow reminders
---

# Portfolio check shards use description and commands rather than a name field

A new VER35 registry shard initially used a `name` field. Reading an existing
shard before verification caught the mismatch: `portfolio_checks.load_registry`
requires exactly `description` and `commands`; the filename supplies the name.
Replace the field, run the registry controls and load the actual repository
registry. A passing feature test alone cannot establish its CI registration.
