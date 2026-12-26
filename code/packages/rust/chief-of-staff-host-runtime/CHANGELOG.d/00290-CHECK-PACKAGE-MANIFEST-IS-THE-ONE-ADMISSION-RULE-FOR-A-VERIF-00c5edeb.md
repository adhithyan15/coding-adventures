- **`check_package_manifest` is the one admission rule for a verified
  package** (D18V V-D2a; #22147): the signed manifest must parse, derive a
  `HostProfile`, and claim no tier above its signing key's `maximum_tier`. An
  empty tool catalogue is not a refusal. The orchestrator spawn paths now use
  the same tier comparison.
