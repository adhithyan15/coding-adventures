### Fixed

- A panic in the event's `clone` or destructor during `publish` left the
  subscribers not yet served with a hole in `seq` and no `Lagged`. They are now
  told: the event is counted as missed (`DropOldest` subscribers also give up
  what was waiting, so the note stays at the gap). The hub itself still
  allocates nothing when publishing.
- The crate documentation claimed the next number is always predictable; with
  an injected `SeqSource` it is not. README and EVT00 now say an id shown to
  another hub may match there.
