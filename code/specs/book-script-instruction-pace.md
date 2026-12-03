# Measuring declared script instruction pace (#20462)

Glyph exposure, explicit sign instruction, retrieval, and independent writing
are different measurements. Keep the existing exposure/closure reports. Add a
report-only instruction-pace section to the canonical ramp/gap report.

Represent and validate `maxNewLettersPerScriptSegment` and
`minLessonsBetweenScriptSegments` as optional non-negative integer policy
values. Missing historical values mean unmeasured, never a default pass.

## Declaration and counting contract

A script or writing lesson can declare three flat frontmatter fields, using
the existing parser's list/scalar grammar:

```
script_units: [ਮ, ਰ, ੇ]
script_unit_atoms: [PA-SCRIPT-RECOG-MA-01, PA-SCRIPT-RECOG-RA-01, PA-SCRIPT-RECOG-LAVA-01]
script_instruction_stage: recognition
```

`script_units` names the actual instructional units, including vowel signs and
language-specific multi-code-point units. Count one declared unit, not one
code point; normalize NFC and reject empty/duplicate units. Parallel atom IDs
must be declared by the lesson's `introduces`, `requires` or `practises`
knowledge lists. Every unit must occur in its teaching body. This is an
auditable author declaration, not an inference that every displayed glyph is
taught, and not qualified-human or learner evidence.

The stage is exactly `recognition`, `modelled-formation`, or
`independent-formation`. Preserve that distinction in every measured record;
recognition/tracing never certifies independent formation. Explicit empty
unit/atom lists declare a reviewed segment with no new sign instruction.
Malformed or partial declarations are errors naming the lesson. Never bulk
add empty declarations to legacy lessons.

Use the same chapter/sequence/ID reading order as continuity and glyph ramp.
Within each track, count a normalized unit only at its first declared
instruction. Reused units and displayed text in ordinary unannotated lessons
do not consume this instruction budget. Between first-introduction segments,
spacing is the count of intervening lessons in that order (excluding both
endpoints), not sequence-number subtraction. Missing declarations in script
or writing lessons remain exact, enumerable unmeasured debt. Tracks with no
such segments are unmeasured, not certified clean. A partial frontier cannot
certify a whole course's instruction pace or detect untagged teaching.

## Output and acceptance

Return measured lesson IDs/units/stages, first-introduction count, predecessor
and intervening-lesson count, budget/spacing violations, and exact unmeasured
script/writing lesson IDs per track. Text and JSON reports must expose this
separately from exposure, closure and writing-stage evidence. Missing policy
is explicit even if declarations exist. Keep existing policy limits and
report-only behavior.

Test the actual loader and `measureRamp`/gap-report callers: wrong policy
types/negatives/nonintegers/nonfinite values, missing policy/metadata, changed
limits, reused units, ordinary exposure, multi-code-point units, real reading
order, known spacing pass/fail, stage distinctions, malformed declarations,
and the real Punjabi three-sign witness. Annotate only that source-backed
witness; retain its visible copying/recognition stage and all content debt.
Regenerate any canonical derivatives affected by its source hash.
