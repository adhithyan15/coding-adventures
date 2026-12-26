---
category: Supply chain & CI pinning
---

# A line scanner for uses: must accept every spelling YAML allows

`toolchain_pins.py` read `uses:` with a regex that allowed no quotes and kept a
trailing slash. `uses: "./.github/actions/rust-toolchain"` and
`./.github/actions/rust-toolchain/` run the same action, but neither matched its
name, so the step skipped the exact-version and required-input checks without a
word. A security review found it.

Teaching the regex those two spellings was not enough: a second review listed
`uses : x`, `"uses":`, flow mappings, block scalars, anchors, tags, path aliases
such as `./a/./b` and an input moved from `with:` to `env:`. So do not scan YAML
by lines when a check must not be bypassed. Parse it, walk jobs and steps,
normalise paths, read an input only from where the action reads it, fail on a
file that does not parse, and add a negative test for each spelling.
