### Changed

- Breaking: `StatusPort` requires `drain(at, DrainLimit) -> Result<Drained, _>`,
  called before the request. `FakeStatusPort` can hold stale frames, chatter
  and fail a drain.

### Fixed

- A status frame the printer sent on its own (completed, phase change,
  notification, unknown type) read as ready. Only a reply to the request is
  accepted now, and waiting input is drained first (Refs #22782).
