# storage-leveldb-bootstrap-publish

`Publish` composes a canonical minimal LevelDB plan and publishes it through a
borrowed directory adapter. It checks `CURRENT`, `MANIFEST-000001`,
`000002.log`, and the fixed staging basename `000001.dbtmp` before any create.
The adapter must provide exclusive creates and an atomic no-replace rename.

The manifest and empty WAL are synced and closed, then the directory is synced
before the staging CURRENT file is created. The staging file is written,
synced, and closed before no-replace publication and a final directory sync.
The routine performs no cleanup or directory creation; partial artifacts and
the receipt's last effect remain available for caller-directed recovery.
