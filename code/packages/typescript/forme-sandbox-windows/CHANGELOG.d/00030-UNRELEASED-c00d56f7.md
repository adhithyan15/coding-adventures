## Unreleased

- Give the integration suite's trusted-Python fixture room on a loaded
  Windows runner: the toolcache copy's budget rises from 60 s to 180 s and the
  first Python test's from 75 s to 240 s. Under a full `build (windows-2025)`
  plan (#17972) the copy was killed at 60 s and both Python tests failed.

