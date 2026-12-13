# storage-leveldb-held-manifest-writer

This owner serializes bounded VersionEdit records into one borrowed manifest
`WriterAt`/`Sync` device. It encodes structured edits itself, bounds supplied
entry counts, and delegates physical fragmentation, exact positioned writes,
and durability acknowledgement to `storage-leveldb-log-durable-append`.

The caller supplies a previously admitted complete logical record end and
retains the file handle. The writer never opens or closes it. Calls advance the
append end only after successful Sync. A write attempt or lost Sync
acknowledgement permanently poisons this owner with the exact first cause; it
does not retry, truncate, reopen, or resolve ambiguous bytes. Cold manifest
replay and tail repair belong to a separate owner.

Caller-owned VersionEdit slices must remain stable during the synchronous
`Append` call. The entry budget counts supplied fields before the encoder
canonicalizes duplicate deleted-file pairs, so emitted entry count never
exceeds the admitted budget.
