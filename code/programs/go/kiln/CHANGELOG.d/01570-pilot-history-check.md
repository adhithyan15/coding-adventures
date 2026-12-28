## KILN22 slice 5b, PR 1: the history check, and lifting `retire-unproven`

- New `kiln pilot history`: from the gate reports of past `push` and
  `schedule` runs of `ci.yml` on `main`, a package may be retired only after 20
  consecutive clean comparisons on each of three hosts over at least 7 days,
  the newest at most 72 hours old. Any unreadable, missing, expired, re-run or
  finding-bearing record means "not proven".
- New job `kiln-pilot-history` (id `kiln-history`, `contents: read` and
  `actions: read`, no head code), required by "CI gate". Its text is held by
  `kiln pilot validate`, as the calling job's is.
- `validate` and `gate` accept a move to `retired` only when that job is wired,
  and refuse one that also edits `.github/` (`retire-with-workflow-change`).
- The API is read with `gh`, not `net/http`: linking `net` made the binary,
  which is also the sandbox helper, depend on the C library.
- No package is retired by this change.
