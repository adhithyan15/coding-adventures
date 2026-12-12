---
category: Workspace & package metadata
---

# Remove a capability manifest from the invalid ledger when it becomes valid

A migrated `required_capabilities.json` can pass its schema check while the
repository metadata suite still fails. The legacy ledger freezes the exact
bytes of each invalid manifest and expects every listed manifest to remain
invalid until it is removed.

Remove the matching key from
`code/specs/data/required-capabilities-v1-invalid-ledger.json` in the same
change as the migration. Run `test_capability_taxonomy.py` to verify that
the ledger still matches the set of invalid tracked manifests.
