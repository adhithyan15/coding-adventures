### Changed

- **Breaking:** `effect` uses effect-machine's deadline API: `PortRequest` is
  `Timed`, a machine must implement `lapsed`, `run_blocking` takes
  `&mut Option<Input>` and events by reference.
- **Breaking:** `UsbFacts::manufacturer` and `name` are `BoundedText`, `status`
  is `StatusBytes`, `DeviceIdBytes::expose` is now `expose_with_serial`, and
  device bytes are cut at a limit.
- `Debug` of `PortCall` and `PortResult` shows written, read and journal bytes
  only as counts.

### Added

- `shown_manufacturer`, `shown_name`; `Slot::LanClient` (fake and suite too).
- HP-P6 to HP-P10; all numbered properties use `cfg(test)`-only defects, gated
  by `tests/no_test_hooks.rs`. A `thumbv7em` build in `BUILD`.
