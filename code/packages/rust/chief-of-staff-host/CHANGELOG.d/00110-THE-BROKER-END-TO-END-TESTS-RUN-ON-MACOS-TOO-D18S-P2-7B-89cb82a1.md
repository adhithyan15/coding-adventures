- **The broker end-to-end tests run on macOS too** (D18S P2.7b).
  - `chief-of-staff-host-test-seatbelt-shim` is a test fixture behind the
    `test-broker` feature, whose body is the production shim's.
  - On macOS the tests pin it in `[hosts.broker]`, so the weather
    reference agent's and the Level 1 composition's channels go through a
    confined broker there as well.
