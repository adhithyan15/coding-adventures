## [Unreleased] — a failing ordering policy is visible

### Added

- `Queue::stuck(topic, subscription)`: the message whose re-ranking the policy
  never finished (`schedule-policy` offers it last).

### Fixed

- A policy that panicked while the queue was indexing a durable change left
  that message out of the index, silently. The queue now stays poisoned until
  reopened.
