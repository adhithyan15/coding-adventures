### Fixed

- The `watchdog` case failed under load: a 2 second watchdog also times the
  start of the session. Cases that need the start to succeed now allow 10
  seconds, and the fake sleeps far longer than that.
