---
category: Security boundaries
---

# A walk that deduplicates paths by name but stats through symlinks can loop forever

The cargo edge walk remembered visited directories by their cleaned name and
used `os.Stat`, which follows links. A crate holding `a -> .` and `b -> .` has
endlessly many names, so it walked `a/b/a/...` until ELOOP. Refuse a link on
any component below the repository root with `Lstat` before reading, and test
with a self-link. The same change found three neighbours: `filepath.Clean`
drops `$VAR/..` before a later variable check sees it, a path outside the
repository was read and then silently left out of the hash, and `os.ReadFile`
on a repository file follows links without a size limit.
