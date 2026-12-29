## Unreleased: fake link time

### Fixed

- `Transport.Fake` now gives a background run the time a request takes to
  cross a link, as `sim://` and a real board do; before, the run stood still
  between requests (#24258). `Sim.link_time/1` is that time for a `Sim` used
  directly.
