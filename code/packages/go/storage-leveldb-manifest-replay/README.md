# Storage LevelDB Manifest Replay

This package decodes bounded LevelDB 1.23 manifest log records into detached
VersionEdit values. The caller supplies an already opened, stable `ReaderAt`.
Reported log corruption, source errors, and VersionEdit decode errors stop
replay and remain sticky. VersionSet ordering and manifest path access are
handled by later layers.
