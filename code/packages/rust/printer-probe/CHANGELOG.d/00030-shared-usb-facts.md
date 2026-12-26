### Changed

* `UsbFacts` and `Interface` are now re-exports of the `host-ports` types; the
  duplicates are gone. Breaking: `device_id` is `Option<DeviceIdBytes>`; build
  it with `DeviceIdBytes::new`, read it with `expose_with_serial()`. Refs #22774, #22777.
