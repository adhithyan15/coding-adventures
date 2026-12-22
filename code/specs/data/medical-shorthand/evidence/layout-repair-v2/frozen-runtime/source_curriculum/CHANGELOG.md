# Changelog

## Unreleased

- Accept an explicit audited dataset adapter for layout-repair data, heldout
  exclusions and exposed regression endpoints. Preserve default v1 behavior,
  numeric resume safety and complete-coverage selection.

- Add targeted question/uncertainty/negative-result/scope/time/multi-clause
  supervision with explicit bytes and limited plausibility checks.
- Audit targets against the complete original corpus and held-out text, and
  retain fresh controlled holdouts and exposed-regression provenance separately.
- Plan complete original and target coverage before balanced rehearsal.
- Add CPU updates over verified old and new signed caches, complete-coverage
  eligibility, fresh versus exposed tests and retained raw/grounded predictions.
- Save bounded numeric optimizer state, exact sampler/runtime/environment pins
  and best eligible selection history for continuation into a fresh run root.
- Revalidate code/input/cache/selected-reader identities after final scoring and
  publish the exact evaluated reader snapshot before the completion report.
