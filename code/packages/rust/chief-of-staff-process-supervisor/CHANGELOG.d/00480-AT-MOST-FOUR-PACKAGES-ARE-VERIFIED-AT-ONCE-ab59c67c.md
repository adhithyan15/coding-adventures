- At most four packages are verified at once
  (`with_max_concurrent_verifications`); the rest wait, oldest first. A
  verification that never returns keeps its slot and its host name until the
  daemon restarts. Adds `running_verifications` and `pending_launches`.
