## Unreleased - Capability taxonomy: device categories (#24092)

- Add `Category::{Audio, Clipboard, Gpu, Serial, Bluetooth, Hid,
  Notification}` and `Category::is_device`.
- **Breaking:** `Capability::new` returns `InvalidTargetFormat` for a device or
  `web-storage:` target outside its grammar, and
  `CapabilitySurfaceSummary` gains `device_capabilities`.
- Add `match_capability_target`; `Manifest::has` uses it, so device targets
  never reach the path or host:port matcher.
- `secure_file` refuses `web-storage:` targets.
