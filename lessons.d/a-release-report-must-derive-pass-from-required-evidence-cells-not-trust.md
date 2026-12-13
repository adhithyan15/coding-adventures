---
category: Testing & coverage
---

# A release report must derive PASS from required evidence cells, not trust a route status

The PF02a responsive gate expanded from light portrait measurements to four
required contexts: light portrait, dark portrait, light landscape and dark
landscape. Its browser run loop correctly recorded coverage for each context,
but the pure helper `finalizeRoute` defaulted to the light portrait context only.
The report builder also trusted an incoming route's `status: "audited"` and
declared all four states as run. A caller that used the default helper could
therefore create a light-only route and receive a false `PASS` from report
assembly.

The fix makes the helper default to the full required matrix and makes report
assembly revalidate every route against that matrix before computing its
verdict. It derives `statesRun` from completed probe cells, adds contexts with
no completed probe to `statesNotRun`, and reports no states as run when the
browser is unknown. Regression tests cover a baseline-only route, missing,
duplicate and unknown cells, malformed matrix labels, partial probe failures
and the no-browser case. The real browser fixture test verifies every expected
viewport pair and includes a dark-only overflow that the light baseline cannot
detect.

### Do this

When expanding a release gate's required evidence matrix, update all helper
defaults and report assembly together. Treat route status as a cached summary,
not proof: recompute completeness from the required context/viewport cells at
the report boundary. Derive state metadata from evidence actually collected,
and test the report builder with deliberately incomplete input, not only the
production run loop. Keep route artifact hashes bound to the bytes that were
served to the browser.
