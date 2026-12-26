---
category: Supply chain & CI pinning
---

# A line scanner for uses: must accept every spelling YAML allows

`toolchain_pins.py` read `uses:` with a regex that allowed no quotes and kept a
trailing slash. `uses: "./.github/actions/rust-toolchain"` and
`./.github/actions/rust-toolchain/` run the same action, but neither matched its
name, so the step skipped the exact-version and required-input checks without a
word. A security review found it.

The fix accepts either quote and strips the trailing slash. When a check selects
steps by a string, add a negative test for each spelling that runs the same code
(quoted, single-quoted, trailing slash), and check that a missing input is
still reported for each.
