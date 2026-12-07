### Fixed — Serialize corpus test workers on macOS

Reuse the Windows one-worker scheduling limit on macOS, where the chapter and
script-pace tests timed out while reading the corpus. Keep every test, its
existing timeout, and the coverage threshold.
