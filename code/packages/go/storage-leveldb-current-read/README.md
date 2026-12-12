# Storage LevelDB Current Read

This package reads one stable, bounded `CURRENT` file view from an already
opened `io.ReaderAt`. It performs one exact read for a positive admitted size,
then validates the pointer contents. It does not select or open a filesystem
path.
