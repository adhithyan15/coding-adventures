## 0.5.3 — check_property_with: property budgets and the property-timeout verdict

- New `pbt::check_property_with`: it honours `PbtOptions::max_retries` and
  `max_shrink_steps`, and gives the property a cooperative `ExecBudget`
  (a step count and, with a clock the caller injects, a deadline). A property
  that trips it fails with `property-timeout`, which no entry point could
  produce before.
- New `budget` module for that handle: `Limits`, `Deadline`,
  `ExecBudget` and `Trip`, re-exported from the crate root. It reads no
  clock of its own. It is the property engine's budget only: fuzzing uses
  `fuzz::fuzz_target_guarded` with `fuzz::Budgets` and `fuzz::StepCounter`
  (the entry before this one), and there is no second fuzz entry point.
- No new dependencies; `PbtOptions` is unchanged (#22650 section 6).
