## Unreleased: a net for panics under any holder (#24263)

- `shared::Shared<T>` holds what a host language holds. A panic in work on it
  becomes an error and the value is discarded. `SharedSim` is now
  `Shared<SimSession>`; `WireLink` can be held the same way.
- `shared::probe` is a deliberate panic for tests, behind `panic-probe`.
