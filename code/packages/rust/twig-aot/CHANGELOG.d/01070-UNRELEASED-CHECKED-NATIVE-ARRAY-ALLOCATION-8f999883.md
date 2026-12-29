## Unreleased — checked native array allocation

- Check array sizes before allocation, preserve scalar and reference tracing rules, and publish a length header only after a successful allocation. Test injected allocation refusal and prove the size guard for all supported widths.
