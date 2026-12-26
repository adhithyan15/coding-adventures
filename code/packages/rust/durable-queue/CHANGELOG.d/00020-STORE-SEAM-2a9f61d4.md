### Changed

- `Queue<S>` is generic over `record_log::RecordStore`; `Queue::open` gives a
  `Queue<Log<M>>` as before and `Queue::open_on` takes any `RecordSource`.

### Added

- `tests/store_faults.rs`: every fault of `FaultyRecordStore` at every call,
  each handled and recovered from.
