## [Unreleased]

### Security

- DV-P3 now holds: NUL-padded serial keys are found, a serial repeated in the
  make, model, command sets or other fields is withheld, and `Debug` of
  `DeviceIdentity` and `DeviceId1284` checks every text field and address.
  The UUID prints as `<redacted>`.
- Re-exports `Serials`.
