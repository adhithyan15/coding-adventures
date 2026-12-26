## [Unreleased] — a lapsed lease is held by default

### Changed

- **Breaking:** `TopicSettings::lapse` (`LapsePolicy::Hold`, the default, or
  `Redeliver`). A lease that runs out, or is cut off by a restart, is held
  with `HoldReason::Lapsed` until `unhold`, unless the topic redelivers.
