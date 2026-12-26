### Added

- `Queue::claim_owner` / `Queue::owner`: a write-once tag of 1 to 32 bytes for
  the program using the queue (DQ-Q13), stored in an owned meta snapshot record.
- `QueueError::OtherOwner`.
