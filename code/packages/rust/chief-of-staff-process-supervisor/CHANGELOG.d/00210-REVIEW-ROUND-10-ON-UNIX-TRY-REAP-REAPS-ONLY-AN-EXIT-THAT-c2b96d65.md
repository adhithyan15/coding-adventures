- **Review round 10:** on Unix, `try_reap` reaps only an exit that
  `has_exited` saw, so no reap can slip in between the check and the
  session kill. The README says how a host ended for cause is reported
  (one error, then `Exited`).

