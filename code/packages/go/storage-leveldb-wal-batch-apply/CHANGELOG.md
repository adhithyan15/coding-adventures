# Changelog

## Unreleased

- Add detached WriteBatch preparation with read-only span access and explicit
  installation into the serialized memtable owner.
- Add checked atomic application of one LevelDB WriteBatch to the Go memtable.
