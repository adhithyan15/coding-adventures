### Fixed - no reload at startup, and discovery outside the lock (#16929)

- The watcher's first poll compared every file against an empty snapshot,
  so every connected browser reloaded about a second after startup with
  nothing changed. The watcher now takes its starting snapshot before it
  begins polling, and a test pins that an unchanged tree reports no change.
- Re-discovery walks the tree and runs `mosaic-compile --describe`
  subprocesses. It ran while holding the server lock, so every request that
  reads the catalogue waited on it. It now runs outside the lock, and the
  new catalogue is swapped in under it, as `handleAPIStories` already did.

