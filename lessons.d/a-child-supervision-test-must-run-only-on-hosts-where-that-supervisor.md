---
category: Cross-platform & Windows BUILD_windows
---

# A child-supervision test must run only on hosts where that supervisor is supported

D174's exact-generated subprocess supervisor supports native Linux and Windows.
The macOS run of PR #20528 therefore failed six tests that tried to launch and
supervise a child on an unsupported host. One raw-capture case also used a
scratch path under `/var`, which the existing canonical no-link policy correctly
refused.

Mark only child-launch and supervision integration tests not applicable on
Darwin. Keep parser and configuration tests active there, and retain generic
legacy runner tests on every platform. Put path-sensitive fixtures beneath a
canonical private scratch root accepted by the real path policy. Do not make the
supervisor claim Darwin support or relax path validation to make a fixture pass.
