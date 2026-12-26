- Pin the application before long-running model work and refuse record creation
  if its code changes during inference, rather than pinning new files to work
  performed by an older already-loaded implementation.

