---
category: CI & GitHub Actions
---

# A roll-up harness must supply valid inputs for every required selector

A production CI roll-up began reading a new selector/result pair under Bash
`set -u`. Its unit-test harness populated older job results but omitted the new
variables, so the harness failed with an unbound-variable error before it
exercised any expected verdict cases. The production check was correctly
fail-closed; the fixture was incomplete.

Give the positive baseline a real unselected pair such as `false:skipped`, then
exercise selected success and rejection cases for selected skips, failures,
cancellations, empty results, malformed selectors, and missing inputs. Keep the
production shell strict; never make absent selector values look like `false`.
