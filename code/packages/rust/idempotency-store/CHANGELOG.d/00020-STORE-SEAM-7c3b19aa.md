### Changed

- `Store<S>` is generic over `record_log::RecordStore`; `Store::open` gives a
  `Store<Log<M>>` as before and `Store::open_on` takes any `RecordSource`.

### Added

- `tests/store_faults.rs`: every `FaultyRecordStore` fault at every call,
  handled and recovered from.
