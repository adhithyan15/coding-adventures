## [Unreleased] - Frozen detection tables (#24244)

### Security
- The exported detection sets (`FS_READ_METHODS`, `FS_WRITE_METHODS`,
  `AMBIGUOUS_FS_METHODS`, `NET_MODULES`, `PROCESS_METHODS`,
  `BANNED_PROTO_PROPERTIES`) are now frozen wrappers. An importer could edit
  them and so change what the analyzer detected. `add`, `delete` and `clear`
  throw a `TypeError`; their type is `ReadonlySet<string>`.
