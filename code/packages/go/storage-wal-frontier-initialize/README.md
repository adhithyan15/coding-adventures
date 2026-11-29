# storage-wal-frontier-initialize

`Initialize` installs the first banked WAL epoch on an empty durable device. It
publishes the initial Resetting checkpoint, prepares all four baseline frontier
copies, then publishes Ready. A restart can repeat the operation after any
interrupted write or barrier; the stable selected checkpoint determines which
step may resume.

The caller holds an exclusive stable interval on the device for the complete
call and any retry. After Ready is durable, an idempotent retry reads only the
two checkpoint pages and leaves subsequent data and frontier progress alone.
