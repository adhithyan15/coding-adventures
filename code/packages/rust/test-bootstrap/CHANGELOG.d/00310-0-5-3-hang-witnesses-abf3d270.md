## 0.5.3 — guarded fuzzing keeps and shrinks a witness for timeouts and OOMs

- `fuzz::GuardedReport` gains `timeout_witness` and `oom_witness`
  (`fuzz::HangWitness`): the first input that timed out or ran out of memory,
  or a shorter one found later. Before, a hang was a count with no input to
  replay.
- `fuzz::Budgets` gains `hang_shrink_probes`: the most extra executions to
  spend minimizing the first witness of each kind. The default `0` spends
  none, so the target is called exactly as often as before. Probes stop at the
  wall-clock budget, and a search that is cut stops at once without building
  further candidates.
- `HangWitness::shrink_complete` is true only if the minimizer stopped by
  itself; a search cut by the probe count or the clock says so.
  `HangWitness`'s `Debug` output redacts the input.
- Additive: `fuzz_target`, `FuzzReport` and every existing `Budgets` field
  are unchanged (#22650 section 4).
