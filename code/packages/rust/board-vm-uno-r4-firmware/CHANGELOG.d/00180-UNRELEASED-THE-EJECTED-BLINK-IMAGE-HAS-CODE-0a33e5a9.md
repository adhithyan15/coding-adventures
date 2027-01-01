## Unreleased — the ejected blink image has code

- **Fixed.** `uno-r4-wifi-ejected-blink` was missing from the list of
  binaries that get `link.x`, so it linked to an image with no code at all,
  with only a linker warning.
- The list moved to `build_support/firmware_bins.rs`, and
  `tests/firmware_bins.rs` fails for any binary of the crate that is neither
  listed as firmware nor as a host tool.
