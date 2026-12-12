---
category: Native extensions & FFI
---

# A pkg-config sysroot can split descriptors between architecture-specific and shared directories

A Cairo build reported that transitive packages were missing even though their
`.pc` descriptors were already unpacked in the selected sysroot. The lookup
path included only the architecture-specific directory, so `pkg-config` could
not see descriptors installed under the shared `usr/share/pkgconfig` tree.

Include both directories from the same sysroot, with the target triplet in the
architecture-specific path:

```bash
PKG_CONFIG_PATH="$sysroot/usr/lib/$triplet/pkgconfig:$sysroot/usr/share/pkgconfig"
PKG_CONFIG_SYSROOT_DIR="$sysroot"
```

Before treating a dependency as absent, inspect the sysroot for its `.pc` file
and check the effective `PKG_CONFIG_PATH`. Do not synthesize a `.pc` file or
install another copy when the real descriptor is already present; the actual
metadata and its paths must remain the source of truth.
