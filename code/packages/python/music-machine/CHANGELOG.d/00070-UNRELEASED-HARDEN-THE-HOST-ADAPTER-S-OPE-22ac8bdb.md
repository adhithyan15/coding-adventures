## [Unreleased] - Harden the host adapter's open

- CWE-367: score opens use `O_NONBLOCK`, so a swapped-in FIFO cannot hang the program.
- CWE-775: a directory swapped in no longer leaks its descriptor.
- Recorded in `required_capabilities.json` that audio output has no schema category.
