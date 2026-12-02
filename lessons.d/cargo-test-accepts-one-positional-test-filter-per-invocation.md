---
category: Rust
---

# Cargo test accepts one positional test filter per invocation

I passed two fully qualified test names after one `cargo test` command while
checking the TF01 preterminal hook. Cargo treats the second name as an
unexpected argument and exits before building or running either test. Use one
shared substring filter when it is unambiguous, or invoke Cargo once per exact
test name. The failed command was only a CLI-usage error; it produced no test
result.
