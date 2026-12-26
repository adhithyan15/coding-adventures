## 2026-12-26: a test for the fetch.sh redirect guard

- `tests/fetch.rs` runs `corpus/fetch.sh` with a stubbed `curl` and checks that
  only the allowed final addresses are kept (CWE-601, now declared). Linux only.
