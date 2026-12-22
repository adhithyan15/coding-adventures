- Re-read only after a failed start or stop, the two paths that can have
  written. `load` re-initialises the backend, so re-reading on a failing
  `inspect` -- which writes nothing and costs an attacker nothing to trigger --
  let one host buy a full state-directory scan per tick. See #12139.
