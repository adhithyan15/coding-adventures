### Fixed

- `open`, `open_salvage` and `compact` could erase or write and then answer
  `Full` because a sequence number or generation had run out. The limits are now
  checked before the first mutation.
