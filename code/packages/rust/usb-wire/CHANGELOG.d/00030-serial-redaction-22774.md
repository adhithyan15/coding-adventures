## [Unreleased]

### Security

- A NUL-, BOM- or control-padded serial key is now redacted; keys are compared
  as letters and digits only, and more spellings count (`SERNUM`, `SERIALNO`).
- A serial repeated in another device-id field is redacted in `Debug`.
- **Breaking:** `parse_string` returns `DescriptorString` (redacting `Debug`,
  `expose()`); the `STRING` and `id::DEVICE_ID` records are no longer public.
- New `serial` module (`Serials`, `is_serial_key`) and `DeviceId::serials`.
