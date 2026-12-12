---
category: Rust
---

# Inspect the pinned compiler sysroot before closing its file profile

The first offline compiler probe refused Rust1.100's sysroot because the
provisional selected-file profile allowed only rlib/rmeta/shared files, while
the directory also contains eight stable_rt sanitizer archives. Inspect the
pinned layout before broadening a profile. The fixed command enables no
sanitizer, so specify and exclude only those known unused archive names;
continue rejecting unexpected entries. Do not silently copy an arbitrary
directory or add a generic archive wildcard just to get a green run.
