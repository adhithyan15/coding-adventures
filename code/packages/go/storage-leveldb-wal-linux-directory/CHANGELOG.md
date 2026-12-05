# Changelog

## Unreleased

- Add a held Linux directory adapter for exclusive creation and syncing of canonical successor WAL files.
- Add exact-spelling positive WAL removal over the retained directory without an implicit sync.
- Add separate cold-cleanup removal for exact parsed WAL names, including zero-number entries, while preserving positive-only `RemoveWAL`.
