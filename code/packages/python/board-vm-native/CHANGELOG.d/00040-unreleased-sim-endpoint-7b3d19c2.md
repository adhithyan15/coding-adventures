- `sim://` (issue #24254): `connect(endpoint="sim://...")` and `SimTransport`
  open the Rust virtual board inside the process, with no hardware and no
  device discovery. `SimTransport.events()` reports pin activity and
  `read_bme280()` reads a sensor through the Rust driver (`SimDeviceError`
  names the failure). `port=`, `via=`, `transport=`, `flash=` and pick options
  are refused with a `sim://` endpoint, and `flash()` on a simulated board
  raises.
