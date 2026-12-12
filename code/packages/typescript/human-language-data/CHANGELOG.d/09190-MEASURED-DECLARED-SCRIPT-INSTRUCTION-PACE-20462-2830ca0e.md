### Measured: declared script instruction pace (#20462)

The policy loader now validates the previously unread one-unit/two-intervening-
lesson knobs. The canonical ramp/gap report measures explicit unit and stage
declarations separately from glyph exposure, retains exact missing-declaration
lesson IDs, and treats missing historical policy or segments as unmeasured.
Canonical reading order is shared with continuity; sequence-number gaps do not
supply spacing credit.

Only the source-backed Punjabi three-sign witness was annotated, as recognition
rather than independent formation. Its existing pace violation is visible; its
book/narration source fingerprints were regenerated. No policy limit, content
gate or human-evidence requirement was relaxed.

The current 63,268-lesson corpus has one measured segment, its one unit-budget
violation, and 1,791 unmeasured script/writing segments. All 23 tracks retain
unmeasured status; zero observed spacing violations on this partial frontier
does not establish spacing compliance.

Validation: TypeScript build; 57 instruction-pace, ramp and gap-report tests;
100% line/statement coverage across instruction pace and the shared order,
97.33% branch coverage. Tests exercise the production policy loader, real
Punjabi source, full corpus, both policy changes, reuse, exposure, multi-code-
point units, missing/malformed declarations and all three stage claims.
