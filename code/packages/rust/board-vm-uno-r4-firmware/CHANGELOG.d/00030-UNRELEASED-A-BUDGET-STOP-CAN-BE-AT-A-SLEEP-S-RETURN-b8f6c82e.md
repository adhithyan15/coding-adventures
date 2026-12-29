## Unreleased — a budget stop can be at a sleep's return

- Test expectation only; the firmware's own code is unchanged. The runtime
  now also checks its budget when a capability call that may have waited
  returns (BVM03, "Instruction Budget"), so the ejected blink program run
  once with the boot budget of 100 stops at the return of the ninth lap's
  second sleep, after 101 instructions (3 of setup, 8 laps of 11, and 10),
  where it used to finish that lap at 102.
