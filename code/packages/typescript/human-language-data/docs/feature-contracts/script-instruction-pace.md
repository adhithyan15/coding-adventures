# Explicit script instruction pace

The canonical gap report (`npm run report -- --format json`) includes
`ramp.scriptPace`; text output includes its unit/spacing violations and
unmeasured segments/tracks. `measureScriptPace` is also a pure exported API.
Its scope is declared script/writing segments. It does not certify instruction
hidden in an untagged ordinary lesson, script closure, writing mastery or human
review.

The optional policy fields `maxNewLettersPerScriptSegment` and
`minLessonsBetweenScriptSegments` must be non-negative integers. Missing fields
remain unmeasured. Existing values stay at one new unit and two intervening
lessons; findings remain report-only.

For an individually reviewed lesson, declare aligned `script_units` and
`script_unit_atoms` lists and one `script_instruction_stage`: `recognition`,
`modelled-formation`, or `independent-formation`. Units must occur in the body
and their atoms must belong to the lesson's knowledge declarations. Empty
lists mean a reviewed no-introduction segment; do not mass-annotate legacy
lessons. Multi-code-point units count once, repeated NFC-normalized units are
free, and spacing counts actual intervening lessons in canonical reading order.

The Punjabi `PA-S02-mamma-rara-lava` annotation records its existing three-sign
recognition teaching. It exposes a pace violation; no learner-facing lesson was
split or credited with independent writing. Other missing declarations remain
exact lesson-ID debt. The [counting contract](../../../../../specs/book-script-instruction-pace.md)
defines the limits and acceptance tests.
