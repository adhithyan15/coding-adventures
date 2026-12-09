---
category: Rust
---

# Native failure assertions should print the registered outcome

- **Category:** Rust
- **Source:** VOS-D208, macOS run 46504910203 / job 142179415046

An isolated native test asserted that the sole registered outcome passed, but the assertion printed only a child-process exit code. The available CI log did not contain the outcome verdict, so it could not distinguish a heap-bound failure, postcondition failure, infrastructure result, or another registered error.

When a failure assertion is the diagnostic boundary, include the existing summary and outcome in its failure message. Keep the scenario and limits unchanged while gathering the reason; do not infer a cause from neighboring concurrent panic output or alter a bound to make an unexplained test pass.
