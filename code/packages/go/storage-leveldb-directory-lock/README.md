# storage-leveldb-directory-lock

This package acquires one nonblocking Linux open-file-description write lock
on the existing `LOCK` file inside a caller-provided `*os.Root`. The lease
retains the opened descriptor and closes it once when any lease copy closes.
The conventional `LOCK` entry remains in place.

Callers must keep the `LOCK` namespace stable while the lease is held. The
kernel lock belongs to the opened file identity, not to the directory entry;
replacing or unlinking the entry can create a different lock identity. Linux
is the supported first profile. Other platforms fail closed with
`ErrUnsupported`.
