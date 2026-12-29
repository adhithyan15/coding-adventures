---
category: Rust
---

# Adding a direct Cargo dependency needs the third-party policy run, not only a build

`cortex-m` was added to the Uno R4 firmware for one `interrupt::free`. It
built, tested and linted, and the name was already in the Cargo allowlist, but
only as a test-only exception, so `third_party_dependency_policy.py` would
have failed CI. The same change set also left two allowlist names stale when
their last user went, which fails the policy too.

After any `Cargo.toml` dependency change, added or removed, run
`python3 code/scripts/third_party_dependency_policy.py --ecosystem cargo check`
(Python 3.11 or later). Being in the allowlist is not enough: check
`test_only_exceptions`.
