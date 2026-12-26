## [0.1.0] - 2026-12-26

### Added

- `probe_asking`, `StatusPort`, `StatusQuery`: the one read-only request, and
  `testing::FakeStatusPort`.
- `probe_each`; `Kind::Several`, `Why::Conflicting`,
  `Problem::NoPrinterInterface`; `roll_mm` on a supported printer.
- Properties PP-P1 to PP-P13, fault, hostile and no-test-hook tests; a
  `thumbv7em` build.

### Changed

- Names in advice are `BoundedText`, checked by `device_identity::admit_name`.
- A model named by a device ID is compared through `ModelKey` only.
- Any continuous width the encoder takes is accepted, not one.

### Fixed

- A known product id with no printer interface was offered a job.
- A device whose ID named another model, or could not be read, and a status
  reply from another model, were offered a job.
- With two printers attached the first was silently chosen.
