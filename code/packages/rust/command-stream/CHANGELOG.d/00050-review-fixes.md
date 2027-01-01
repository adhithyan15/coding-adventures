## [0.1.0] — first release, continued

### Fixed

- `Rule`s declared on an array item are now checked for every item.
- `Action::Count` now counts from what earlier actions of the same transition
  wrote, not from the registers before it.
- A terminated payload may reach exactly `max_payload_bytes`, and one with no
  room for its terminator is refused; parser and encoder share the bound.
- `Record::encode_into` leaves the buffer unchanged when it refuses a value.

### Added

- Documentation of what `Mode::Strict` does not judge and that
  `Mode::Lenient` output must never authorise sending.
- A fuzz target with inputs up to 64 KiB.
