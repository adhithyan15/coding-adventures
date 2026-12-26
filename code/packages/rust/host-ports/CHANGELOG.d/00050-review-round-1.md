### Changed

- **Breaking:** `UsbFacts::serials()` is removed. `shown_name()` and
  `shown_manufacturer()` now return `None` for a name that may identify the
  unit, decided by `device_identity::admit_name`.
- `Debug` of `HttpRequest` shows `scheme://host[:port]` or `<url>`; never the
  path, query, fragment or user information.

### Fixed

- A shown name could repeat a serial under an unknown or full-width key, its
  last characters, or a serial-shaped word when there was no device ID.
- A URL without `//`, or with `/`, `?` or `#` in the password, printed the
  password.
