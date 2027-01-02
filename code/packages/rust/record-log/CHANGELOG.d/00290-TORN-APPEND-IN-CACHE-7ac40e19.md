### Fixed

- The fake medium wrote a torn append straight to durable bytes, so a process
  restart did not see it and a power cut could not lose it. It is now visible
  and unsynced, like any other write (DQ00 fake).
