## Unreleased — current_time_ms reads the store clock

### Changed

- `DataStoreEngine.current_time_ms()` is now an instance method returning the store's clock; it can no longer be called on the class. Real time remains the default.

