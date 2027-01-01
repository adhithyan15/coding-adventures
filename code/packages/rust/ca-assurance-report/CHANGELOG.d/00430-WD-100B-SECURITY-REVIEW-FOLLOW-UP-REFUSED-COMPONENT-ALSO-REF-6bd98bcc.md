- **WD-100b security-review follow-up.**  `refused_component` also refuses any win32 child component with a `:`
  (alternate data streams and device suffixes), takes the reserved stem before the first `.` with trailing spaces
  trimmed (`CON .txt`), and adds `CONIN$`, `CONOUT$` and `COM`/`LPT` with a superscript 1, 2 or 3.  `CLOCK$` and
  fullwidth `CON` stay ordinary.  Fixture test now 141 cases.  `effect_certificate.json` regenerated again (only
  `source_digest`; capabilities unchanged).
