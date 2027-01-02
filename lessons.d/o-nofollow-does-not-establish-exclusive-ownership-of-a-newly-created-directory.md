---
category: Security boundaries
---

# O_NOFOLLOW does not establish exclusive ownership of a newly created directory

`O_NOFOLLOW` rejects a symlink at the final component; it does not prove that a
name opened after `mkdirat` still identifies the directory that call created.
Pin the parent directory handle, check its effective-UID owner and write mode
when opening it and again immediately before each creation, then check the
opened child directory's owner and private mode before returning or transferring
its handle. Do not delete a name after failed child validation: without a
descriptor returned by `mkdirat`, the name is not proven to identify the
directory created by that call.

State the boundary accurately. These `fstat` checks do not prove inode equality
between `mkdirat` and `openat` and do not defend against hostile same-UID or
privileged namespace changes. They inspect Unix mode and owner data, not every
ACL or filesystem policy.
