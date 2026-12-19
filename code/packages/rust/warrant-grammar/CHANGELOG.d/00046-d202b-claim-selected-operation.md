# Unreleased — D202b claim selected-operation participation

- Ordinary unmonitored exhaustive, property, and fuzz negative controls now
  require the selected faulted adapter to return during the same predicate
  evaluation before a false result can count as detection. A false value from
  a short-circuited target is still a public failure/counterexample where it
  was before, but it is privately inconclusive and cannot be donated across
  cases or shrink/minimization probes. Scalar replacement counts as a completed
  adapter even when it makes no native call.
- The unfiltered real-writer regression covers a skipped target, a later real
  detector, all three claim tiers, scalar replacement without native entry,
  exact 40-row TAP/manifest registration, and native-call counters. It checks
  generated helper-name compatibility against valid bare native exports.
  Public verdicts, stats, failure IDs, registration order, and manifest fields
  are unchanged.
- The claim profiles and ordinary examples are the only D202b profiles closed
  by this slice. Monitors, tables, roles, postconditions, drivers, and other
  suite profiles remain open; full generated-output compatibility and final
  shared-generator regeneration remain pending.
