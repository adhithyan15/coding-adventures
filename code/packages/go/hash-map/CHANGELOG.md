# Changelog

## Unreleased

- Add focused nil/zero and byte-key/value ownership compatibility checks.

- Added a sorted snapshot cursor with detached key bytes and stable exhaustion.

- Documented byte-key identity, key ownership, shallow generic-value copying,
  zero-value and nil-receiver behavior for the existing Go map adapter.
- Added exhaustive short histories against a raw-byte association-list
  model, seeded and native replayable fuzz histories, ownership regressions,
  and an external module consumer. BUILD now includes vet, race, build and a
  count-bounded fuzz pass.
