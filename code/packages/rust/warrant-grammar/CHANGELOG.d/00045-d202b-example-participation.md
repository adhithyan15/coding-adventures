# Unreleased — D202b example selected-adapter participation

- Typed ordinary-example negative-control evaluation now records whether the
  selected faulted adapter returned during that same member evaluation. A
  false result is creditable only after that return; a skipped target cannot
  inherit a false result from another operand. A true result remains
  no-detection even when short-circuiting skips the target, and panic or a
  non-Boolean result remains inconclusive. Scalar replacement faults remain
  valid adapter completions when they do not invoke a native export.
- The new unfiltered writer fixture checks a short-circuited two-operation
  example against real native-call counters and manifest `caught_by` output.
  It preserves positive example evaluation, public verdicts and panic
  behavior. The claim-level exhaustive/property/fuzz classifiers still need
  selected-adapter participation tracking; other D202b profiles and final
  generated-output compatibility remain open.
