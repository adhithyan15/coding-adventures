### Added

- `ModelKey`, `DeviceId1284::model_key`, `DeviceIdentity::model_key`,
  `model_matches` and `shown_model`: a model that may not be shown still
  chooses a driver.

### Security

- Enclosed, segmented and dingbat letters and digits are read as plain, so a
  serial written with them is recognised.
