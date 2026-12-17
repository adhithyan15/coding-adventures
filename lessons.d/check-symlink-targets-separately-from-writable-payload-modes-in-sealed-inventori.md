---
category: Supply chain & CI pinning
---

# Check symlink targets separately from writable payload modes in sealed inventories

A read-only artifact preflight tested `lstat().st_mode & 0o222` on every
inventory entry. The check stopped at a contained npm executable symlink,
whose usual mode is 0777 even when its target is a sealed read-only file.
Symlink mode does not express target write authority. Check writable bits on
regular files and directories; separately resolve every symlink, require its
target to stay within the artifact, and verify target bytes through the
regular-file inventory. Retain the interrupted preflight as a harness setup
failure and rerun the corrected check before claiming qualification.
