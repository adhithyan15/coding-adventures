# Changelog

## Unreleased

- Expose the exclusive physical end of the most recently delivered complete
  logical record without changing record or replay behavior.
- Add one-block-at-a-time LevelDB logical replay with typed physical and logical reports.
- Add opt-in replay from an initial byte offset with bounded resynchronization.
