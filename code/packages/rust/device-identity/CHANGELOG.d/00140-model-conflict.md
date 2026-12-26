### Added

- `model_conflict()` on `DeviceId1284` and `DeviceIdentity`, and
  `ModelKey::is_conflicting()`.

### Fixed

- A device ID naming disagreeing models (`MDL:A;MDL:B;`, `MDL:A;MODEL:B;`) no
  longer picks the first: it matches nothing and shows no model (Refs #22782).
