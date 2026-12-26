## Unreleased — inject the expiry clock

### Changed

- `Store` and `Database` take an optional millisecond `clock`; expiry tests pass their own (CI-S16, #22857). `current_time_ms()` stays the real clock.

