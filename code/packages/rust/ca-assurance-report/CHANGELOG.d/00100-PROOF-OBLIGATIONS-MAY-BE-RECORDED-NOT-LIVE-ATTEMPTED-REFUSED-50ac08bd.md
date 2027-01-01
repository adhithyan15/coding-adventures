- Proof obligations may be recorded `not-live` (attempted, refused by the
  tooling, with the blocker in `note`): such a claim has no proof block and cites
  no proof id, rung E5 is `not-live` rather than `fail`, and CWE-208 / CWE-400
  become *unapproved exemptions that quote the recorded blocker* instead of an
  open row. Erasing the entries is not an acknowledgement: a spec that declares
  `secret` labels or `steps` bounds without an entry still fails closed
  (`UncoveredClaim`), and a missing proof manifest still fails to load. The bench
  manifest is optional (no manifest, no benchmark evidence to cite).
