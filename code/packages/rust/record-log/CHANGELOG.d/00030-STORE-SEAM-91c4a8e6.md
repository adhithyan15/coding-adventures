### Added

- `RecordSource` and `RecordStore`, the traits a crate built on the log takes
  instead of `Log<M>`, and `LogSource`.
- `FaultyRecordStore` (feature `fake`): refused calls, lost replies, damaged
  and omitted records.
