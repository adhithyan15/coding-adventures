### Fixed

- The Windows resolver's long continued-entry regression now exercises the
  complete resolver while keeping fixture setup outside its strict one-second
  hang guard. It still checks the exact refusal reason and subject manifest
  for both byte and line limits.
