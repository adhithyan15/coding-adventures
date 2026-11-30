---
category: Rust
---

# A kernel read report cannot be used as a Debug assertion message

A negative PIF-reader test used `assert!(matches!(result, Err(...)), "{result:?}")`.
The success type is `ReadReport`, which intentionally does not implement
`Debug`, so the test did not compile even though it only intended to format the
failure case.

Use a static assertion message or match the error before formatting a type that
implements `Debug`. Do not add debug formatting to an assertion unless every
variant in the success and failure types supports it.
