## 0.1.0 — vector format and runner

### Added

- UI96 brick 1: the vector schema of section 10.1 as JSON, a bounded parser
  whose errors never repeat the input, and a runner with injected input and
  agent drivers and an injected clock.
- Three vectors for the conformance counter app, embedded as `corpus::COUNTER`.
- A vector whose driver is missing or a stub is `NotLive`, never a pass.
