### [Unreleased] KILN22 slice 4b follow-up: evidence held by name (#23740)

- Pilot gate (CWE-693): `evidence-removed` now also refuses a property test or
  fuzz target moved to another action, or a target renamed without its prefix,
  when the counts are unchanged.
