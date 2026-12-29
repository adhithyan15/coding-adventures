## Unreleased — the fake backend implements the pin release

- BVM22 migration step 1. The test `FakeBackend` implements
  `Esp32Backend::release_gpio`, now required. This package had no changelog;
  it starts sharded.
