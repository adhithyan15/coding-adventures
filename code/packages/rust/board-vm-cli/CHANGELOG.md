# Changelog

## Unreleased

- Adopt bounded `sim://` observer accounting: retain up to 128 events and print
  at most 24 per exchange,
  report retained-event hiding separately from known HAL drops, and distinguish
  saturated or inconsistent counters with `HAL event loss unknown`.
- After a response-encoding error, drain and report already-observed events;
  logging I/O errors are ignored and no event replay is implied.
