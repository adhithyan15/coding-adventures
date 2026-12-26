---
category: Rust
---

# Generated warrant_evidence test runners reject --test-threads, so pass runner flags only to libtest targets

Verifying a branch that touched 41 Rust crates, I ran
`cargo test --locked -- --test-threads=2` in each one. In 28 crates the
`warrant_evidence` test failed in 0.00 s, which looked like a regression.
It wasn't. Those targets are generated with `harness = false` and run their
own runner (`test-bootstrap`). That runner accepts only `--seed` and
`--sabotage` and exits 2 on anything else:

```
test-bootstrap: unknown argument "--test-threads=2"
```

`vos-link`'s `d171b_paired_writer` failed the same way, one level removed:
it calls the generated `run_main`, which reads the process's own arguments.

Arguments after `--` go to *every* test binary of the package, libtest or
not. So:

- Run `cargo test --locked` with no runner flags when a package has
  `harness = false` targets. Limit threads with `RUST_TEST_THREADS=2`,
  which libtest reads and custom runners ignore.
- Or pass flags to one target at a time: `cargo test --test <name> -- ...`.
- A test that fails in 0.00 s with exit status 2 is usually an argument
  error, not a test failure. Read its stderr before calling it a regression.
