- A spec that is not a version or a range of versions is now refused, in the
  manifest's four dependency fields, in `overrides` and in the lockfile's own
  entries (CWE-494, CWE-829, #22955). `npm ci` 11.13.0 fetched and installed a
  URL spec in place of the locked package when the versions matched. A
  sibling's lockfile entry may hold no address, other name or link, and an
  installed name part may not end in `.` or `~`.
  The range after `@` in an override key is held to the same rule.
