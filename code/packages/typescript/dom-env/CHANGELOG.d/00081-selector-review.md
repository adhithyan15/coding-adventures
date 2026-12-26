## 0.1.0 - 2026-12-26

### Fixed

- Moving or removing forms that radios name is now stopped by
  `maxWorkPerTask`, and clearing many of them settles the radios once.
- Changing any element's `id`, not only a form's, re-checks the radios that
  name it.
- `matches`, `closest`, `querySelector` and `querySelectorAll` called with no
  argument throw `TypeError`.
