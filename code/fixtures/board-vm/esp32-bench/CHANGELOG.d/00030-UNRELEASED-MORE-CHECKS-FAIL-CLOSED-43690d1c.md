## Unreleased — more checks fail closed

- `compare.py` refuses a summary without `requested` or `corrupt`, so the
  pilot run's summaries (which record neither) are no longer compared.
- An upload record needs exactly one `espruino-put` line, ASCII digits, at
  least one attempt and fewer restarts than attempts.
- `compare_interp.py` takes a run's board from its own record, refuses a run
  naming none or whose cells disagree, and requires the upload record of every
  Espruino control. A cell that needed more than one upload is marked `†`.
- The Espruino README shows how to reproduce the sanitizer reports.
