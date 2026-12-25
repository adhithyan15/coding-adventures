## E1: the evaluator and the label-audit preparation (2026-12-25)

- `e1/`: the E1 evaluator (README 19.16). It refuses to read the 2018 test split without a
  committed freeze record whose digests match, a passed label gate and the cross-year
  exclusion list, and it records the read so that a second one is refused.
- `e1/e1_audit.py`: draws the pre-registered 200-label audit sample (train only) and an
  empty verdicts file. Nothing has been judged.
- No arm has been run or scored on 2018 test. There is no runner for E or F yet.
