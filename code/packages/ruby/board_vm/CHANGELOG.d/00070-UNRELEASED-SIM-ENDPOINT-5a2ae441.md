## Unreleased: sim endpoint

- `sim://` (issue #24254): `BoardVM.connect(endpoint: "sim://...")` and
  `SimTransport` open the Rust virtual board inside the process, with no
  hardware and no device discovery. `SimTransport#events` reports pin activity
  and `#read_bme280` reads a sensor through the Rust driver (`SimDeviceError`
  names the failure). Options that name hardware are refused with a `sim://`
  endpoint, and `flash!` on a simulated board raises.
- `connect` takes `device_discovery:`, how the host's devices are listed
  (default `Native.discover_devices`). A panic in a `sim://` call raises
  instead of aborting Ruby, and closes that board. `read_bme280` is
  provisional until BVM26 R1 and replaces stored program slot 1.
