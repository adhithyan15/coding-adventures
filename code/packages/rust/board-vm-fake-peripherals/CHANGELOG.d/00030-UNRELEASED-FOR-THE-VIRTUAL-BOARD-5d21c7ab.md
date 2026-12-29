### Added

- `FakeBus::with_clock`: the bus may own its clock. `FakeBus::new` is
  unchanged.
- `FakeBus::boot_us`, and `Input::Level`, a level a test holds on a pin.

### Changed

- `Part::Custom` requires `Send`.
