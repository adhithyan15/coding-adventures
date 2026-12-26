### Fixed — a malformed part map is refused, not read as empty (#22282)

`validate(def, Some(json))`'s part map was read leniently, so a document that was not JSON, was truncated,
or lacked its array became an empty set. Validation then ran against
nothing. That was never a clean bypass, but always a wrong answer:
- every reference was reported unknown, blaming source that was fine;
- a source with no references passed vacuously;
- a nameless entry was dropped silently.

The document is now deserialized into a typed shape, and any defect is a
single `MalformedPartMap` error, raised before anything is checked. Defects include:
not JSON, every truncation, a byte-order mark, trailing data, a missing or
mistyped array, a nameless entry, a duplicate key (CWE-436), the
producer's own serialisation-failure fallback, and nesting that would
overflow (CWE-674). `unmatched_parts`, which has no error channel, reports every part as unmatched for a map it cannot read, never none. `moslayout-compiler` is a new dev-dependency, so the tests attack the real producer's output.

The diagnostic is one line of at most 160 characters of serde's message,
printed with `{:?}` (CWE-117). `None` still skips these checks on
purpose (UI14/UI15 §9).

The new test file is failing-first, and every mutant is killed except one
equivalent mutant: removing the `{:?}` escaping, which serde already
applies to quoted input.

