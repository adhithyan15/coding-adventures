---
category: Cross-platform & Windows BUILD_windows
---

# A test that splits CARGO_MANIFEST_DIR at slashes only fails on Windows

`env!("CARGO_MANIFEST_DIR")` is spelled the host's way. The http1-client supply-chain walker split it at `/`, so on Windows the first `..` discarded the whole directory and no manifest was found. Normalise the separator (or use `std::path`) where the directory enters, and test the Windows spelling on every host by passing the separator in.

When reading such a log, note that a `panicked at` line from a `catch_unwind` control is not a failure; look for `... FAILED`.
