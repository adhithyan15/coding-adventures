## [Unreleased] — ids carry an incarnation

### Changed

- **Breaking:** `MessageId` is `{number, incarnation}`, and `open` takes a
  `NonceSource`. A new incarnation is drawn at every loss.

### Fixed

- After a salvage, a token or id from before could act on a new message.
