---
category: Rust
---

# Test-only follow-up helpers should arrive with their first callers

A staged Rust test change introduced helper functions before the next planned
acceptance commit added their callers. Unit compilation warned about the
unused helpers, and strict Clippy correctly failed on `dead_code`.

Keep each intermediate commit buildable: add a helper with its first caller,
or leave it out until that caller lands. Do not add a broad dead-code allowance
for test-only staging.
