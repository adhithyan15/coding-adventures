## [Unreleased] — four ways to confuse or repeat work

### Fixed

- Every new queue draws an incarnation, so a token from one medium cannot act
  on its replacement.
- `claim_owner` answers `LossUnacknowledged` on a queue without a tag until
  the loss is acknowledged.
- A delivery held in doubt keeps its compact key busy.

### Changed

- **Breaking:** `get` returns `Result<Option<MessageView>, _>`; a stale id is
  `StaleIncarnation`. `MessageId::first` is gone.
