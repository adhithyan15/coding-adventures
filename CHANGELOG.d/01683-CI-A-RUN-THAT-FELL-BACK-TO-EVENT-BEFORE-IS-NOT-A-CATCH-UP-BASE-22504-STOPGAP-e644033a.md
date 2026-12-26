### CI: a run that fell back to event.before is not a catch-up base (#22504 stopgap)

- A main push run may now use another run's head as its diff base only if
  that run proved its coverage: it used a catch-up base, or ran the forced full
  build. The detect job records this in the step `Record proven catch-up
  coverage`; a skipped, missing or unreadable step never counts.
- Green scheduled and `full_build` dispatch runs on `main` can now be the base.
  They are how the chain starts, and restarts after a range over the cap.
- Until the first green full build, `main` push runs build
  `event.before..HEAD`.
