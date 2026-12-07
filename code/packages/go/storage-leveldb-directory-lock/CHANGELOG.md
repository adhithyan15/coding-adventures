# Changelog

## Unreleased

- Add a copy-safe LevelDB directory lease backed by Linux open-file-description locks.
- Fail closed on platforms without the supported lock backend.
