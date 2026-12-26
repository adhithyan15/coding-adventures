## Unreleased — tighten-only DeterministicLink limits

### Changed

- `DeterministicLink` takes optional keyword limits that can only tighten the built-in caps; cap tests use them instead of patching module constants (CI-S16, #22857).

