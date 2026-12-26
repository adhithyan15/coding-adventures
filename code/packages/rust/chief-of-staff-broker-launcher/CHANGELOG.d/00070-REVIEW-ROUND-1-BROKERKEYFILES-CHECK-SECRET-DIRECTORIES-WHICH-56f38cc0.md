- Review round 1: `BrokerKeyFiles::check_secret_directories`, which skips
  a directory that does not exist yet; the daemon calls it at startup too.
