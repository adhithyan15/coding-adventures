### CI: a run that fell back to event.before is not a catch-up base (#22504 stopgap)

- A main push run's diff base is now chosen in two tiers. First, the newest
  run that proved its coverage: it used such a base, or ran the forced full
  build. The detect job records this in the step `Record proven catch-up
  coverage`; a skipped, missing or unreadable step never counts as proof.
- Second, the newest successful push run's head, as before. A run that uses it
  records no proof.
- Runs are listed with one request per event, at most 33 API requests in all.
- Green scheduled and `full_build` dispatch runs on `main` can now be the base.
  They are how the chain starts, and restarts after a range over the cap.
- Until the first green full build, the range is what the newest-green-push
  rule gave before.
