# DB21o3 — Use the shared exact ReaderAt in framed SST block reads

Use [the checked exact read](DB21o1-go-storage-exact-read-at.md)
inside the existing `storage-sst-bounded-block-read` package.
Retain its existing public `Read` signature and preserve the identity
of the package's existing exported errors for its callers. The errors
for nil ReaderAt, raw count outside the buffer, and short read with
nil error should be the same values supplied by the shared primitive.

Check a nil reader first. Then resolve the same framed extent from the
handle and caller-supplied bound. Allocate a private destination only
for an approved frame, delegate the full read to the shared primitive,
and pass the completed frame to the same uncompressed trailer decoder.
Preserve the checked lower codec errors, one-call device trace,
extent refusal order and fully detached payload.

Keep existing regression tests and add a public identity check for the
shared errors. Replay the earlier reader's independent exact boundary,
joined fault, impossible count, detached ownership and checksum
cases. Update the pinned mutation controls for the composed source
and run native and portable gates with the new single graph edge.

Backlog: https://github.com/adhithyan15/coding-adventures/issues/20846
