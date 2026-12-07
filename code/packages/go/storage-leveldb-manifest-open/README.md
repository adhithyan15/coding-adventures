# Storage LevelDB Manifest Open

This package opens the exact descriptor basename selected by a held
`io/fs.FS` directory view. It checks `CURRENT`, retains the selected manifest
file handle, and exposes its bounded metadata and `ReadAt` view. It does not
decode or apply VersionSet state.
