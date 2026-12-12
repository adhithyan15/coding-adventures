## 0.5.2

- Manifest writes now check every parent path component for symlinks or Windows reparse points and create missing directories one at a time. Added `manifest::validate_regular_file` for checked consumers and `manifest::remove_if_present` for fixed cleanup. Both refuse linked parents and non-regular final entries; cleanup is idempotent and does not create parents. This rejects links present at validation time, with no claim of protection from concurrent directory swaps.
