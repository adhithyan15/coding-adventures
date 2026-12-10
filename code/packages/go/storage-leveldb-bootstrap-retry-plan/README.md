# storage-leveldb-bootstrap-retry-plan

This pure package composes explicit suffix-write actions for a detached
bootstrap snapshot admitted by `storage-leveldb-bootstrap-assess`. It performs
no filesystem I/O and never removes or truncates files.

Partial MANIFEST and `000001.dbtmp` observations produce a `VerifyExisting`
action followed by `WriteAt` at the observed byte offset with only the exact
canonical suffix. A complete prefix emits no empty write. The ordered action
lists re-sync existing data files and the directory before CURRENT publication;
an already visible CURRENT is re-verified and synced before ordinary database
validation.

Action plans do not carry authority. A future executor must acquire one
directory lease, recapture the namespace, recompute the plan under that lease,
verify exact existing bytes and inode identity on retained no-follow handles,
and preserve the first error while closing all handles. Raw bytes cannot prove
that an earlier sync occurred. An unrecognized snapshot returns
`ErrUnrecognized` with no actions; retry and cleanup are outside this package.
