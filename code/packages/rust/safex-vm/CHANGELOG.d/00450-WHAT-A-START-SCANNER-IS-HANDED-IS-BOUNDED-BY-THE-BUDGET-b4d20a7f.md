### What a start scanner is handed is bounded by the budget

- A scanner's work is not metered, and it was given the whole window: one that
  read all of it, then clamped its answer, passed every check and made each
  refused call cost the length of the text. The text handed to any scanner, the
  built-in one included, now ends at the last character boundary within the
  budget. Answers, `Usage` and errors do not change.
- The skip charges its meters through one checked `Meters::pass`, with a Kani
  harness beside the other meter proof (not run for this change).
- The fixed workspace sizes are also checked at compile time, on every target.
- `conformance` shows in the docs, and `LeadSet::from_bytes` lets another crate
  build sets to test its scanner with.
- Tests: what a recording scanner is handed, with a skip that ignores the budget
  and one that does not cut the text as controls; the same, without a clock, in
  the hostile suite; liars that land before the offset or past the text, or
  miscount absurdly, on both routes.
