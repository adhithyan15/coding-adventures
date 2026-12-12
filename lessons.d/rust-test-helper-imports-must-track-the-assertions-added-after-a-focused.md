---
category: Rust
---

# Rust test helper imports must track the assertions added after a focused run

After the proof-side negative goal-record test passed, its positive `Claim` control was added
using `Environment::new` without restoring the removed import. A focused run before the last
test edit does not validate that edit; re-run the new integration test after every assertion
change, then run package lint.
