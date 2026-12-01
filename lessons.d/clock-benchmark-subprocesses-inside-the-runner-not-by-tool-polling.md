---
category: CI & GitHub Actions
---

# Clock benchmark subprocesses inside the runner, not by tool polling

The tool interface can return a still-running process only at polling
intervals. Timing from when a tool call starts until it returns can therefore
round a fast command up to a 10- or 45-second interval and turn orchestration
delay into a false performance result. For subprocess benchmarks, take a
monotonic clock immediately around `subprocess.run` (and capture the child's
CPU usage separately); keep polling time outside the measurement. Label cold
compile, warm compile, and metadata-export phases separately, and compare
outputs byte-for-byte so the faster run is doing the same work.
