## M5 security review fixes

- A separated repetition is also probed over several rounds, so a split that
  falls between later rounds is warned about. `explain` and `compile` called
  such patterns clean (for example `any number of "a", separated by at least 1
  of "a"`).
- A snippet holding a capture, hidden or not, is now refused inside `except`
  and `optionally wrapped in`, as the hand-inlined form is (SAFEX23 §4.4).
- A step's stop list is compared once, not once per place a snippet puts it.
- The version check lexes only the start of the first line, so the token budget
  comes first. A version other than 1 is also refused after parsing.
- `explain` names at most 32 captures of a pattern and writes at most
  `ExplainLimits::max_report_bytes` (new, 256 KiB); what is left out is said
  to be `NOT SHOWN`.
- New `LoadError::HardLinked`.
