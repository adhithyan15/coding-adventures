### Added

- `port_path`: which text is a serial port path, and which of an upload
  tool's reports may be opened. The one rule for the SDKs, the device scan and
  both upload-output parsers: a scannable name (letters, digits, `.`, `_`, `-`
  after `/dev/`), `COM<n>` on Windows, or exactly the port the user gave.
