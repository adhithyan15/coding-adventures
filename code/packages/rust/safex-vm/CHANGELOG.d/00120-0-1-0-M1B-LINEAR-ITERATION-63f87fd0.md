## 0.1.0: M1b, linear iteration

- `find_all`, `split` and `replace` remember the states that led nowhere
  (Reps, TOPLAS 1998), so later searches do not read them again. Spans and
  captures are unchanged: compared with the memo off on 36,300 seeded cases.
- On `.*[^A-Z]|[A-Z]` over `A`×N the steps are 3,260 / 6,510 / 13,010 / 26,010
  for N = 250 / 500 / 1,000 / 2,000 (before: 283,627 / 1,129,752 / 4,509,502 /
  18,019,002), and 13,000,010 for N = 1,000,000.
- The marks use the part of `max_vm_workspace_bytes` that one search does not;
  `Usage::memo_bytes` reports their peak. With no room the old behaviour and
  its typed errors are what remain.
- **Spec change** (SAFEX21 §5.2): the modelled bound for iteration is
  `3 × P × (N + 1)` match steps and `(P + 2) × (N + 1)` decode steps while the
  marks fit.
