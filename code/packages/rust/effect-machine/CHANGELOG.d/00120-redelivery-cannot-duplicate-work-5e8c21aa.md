### Fixed

- A `handle` that queued an effect and then panicked was asked again, queued it
  again, and both were performed. What an unfinished step queued is now
  discarded unperformed.
- A sink that failed on every call could let the event queue grow on each
  re-entry. Waiting events are now delivered before anything new is handled.

### Added

- `Outbox::pending_events` and `Outbox::dropped_effects`.
