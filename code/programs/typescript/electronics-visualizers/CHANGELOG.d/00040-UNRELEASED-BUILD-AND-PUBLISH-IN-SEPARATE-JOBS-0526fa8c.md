## [Unreleased] - Build and publish in separate jobs

- The deploy workflow builds `analog-waveform` after installing it, which its
  build had been missing. It builds with read access only, checks `dist/` and
  publishes from a second job that runs nothing from the repository.

