# storage-wal-witness-publication

`Publish` validates both layouts, captures the complete physical WAL reservation, admits the mixed legacy/witness prefix, prepares and encodes the entire transaction before writing, then writes each record and its adjacent witness with one flush per slot. It returns an append receipt for the last attempted slot and counts only acknowledged slot barriers. The `Published` plan is returned only after every record and the witness are acknowledged. This package writes only the WAL reservation; a caller owns the stable serialized device interval and later data application.

Run `sh BUILD` on Unix. `BUILD_windows` lists the direct Go commands for Windows.
