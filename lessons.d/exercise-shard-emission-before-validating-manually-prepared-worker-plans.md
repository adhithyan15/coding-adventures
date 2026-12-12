---
category: Testing & coverage
---

# Exercise shard emission before validating manually prepared worker plans

The adaptive PR planner validates its selected partition before calling
`plan.Write`. `plan.Write` stamps `SchemaVersion` to the current version, so a
producer that leaves the field zero fails its own strict validation even
though the persisted format would otherwise be valid. A worker test built from
a hand-authored plan with `schema_version: 1` could not catch this producer
failure.

Set the schema version when constructing the plan, and test the positive path
through the real emitter: emit an eligible weighted plan, read the persisted
file, validate its selected partition, and assert the CI selection output.
