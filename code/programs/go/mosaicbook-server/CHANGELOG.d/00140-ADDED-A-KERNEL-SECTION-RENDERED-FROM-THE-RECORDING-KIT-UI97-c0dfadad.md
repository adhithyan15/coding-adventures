### Added - a Kernel section rendered from the recording kit (UI97 brick 3, #24020)

- A **Kernel** sidebar group shows each kernel primitive's outline, reader
  transcript and checker findings, from the dumps `mosaic-kit-dump` writes
  into `kernel/`. Kernel / Button: enabled, disabled, long name, hostile name.
- `GET /api/kernel` and `GET /kernel/{primitive}/{story}`. The reader is
  bounded, its errors quote nothing, and pages are escaped by `html/template`
  under a CSP with no script.
- `--check` fails when a primitive on the roster has no Kernel entry, when a
  dump does not parse, and when a file is there that the roster does not name.
- Below 640 CSS pixels the sidebar and preview stack and the backend tabs wrap.
- Tests run the compiler paths against a fake compiler (the test binary
  itself), so `mosaic-compile` is not needed.
