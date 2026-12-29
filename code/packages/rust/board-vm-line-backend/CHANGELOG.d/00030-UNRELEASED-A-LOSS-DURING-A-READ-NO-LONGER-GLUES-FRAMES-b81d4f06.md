### Fixed

- A loss reported by the interrupt while `RxRing::pop` was reading could leave
  bytes from before the hole to be joined to bytes after it. `pop` now reads
  `head` again once it sees a loss. `PopHook` lets tests drive the interrupt at
  each point of a read.
