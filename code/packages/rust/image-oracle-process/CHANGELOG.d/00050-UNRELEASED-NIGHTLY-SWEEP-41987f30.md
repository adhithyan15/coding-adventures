## [Unreleased] - nightly sweep (image-oracle-process)

### Added

- `Tool::PngImage`: netpbm `pngtopam -alphapam` as the PNG reference.
- The named workaround `giftext-empty-comment`: `giftext` alone is given a GIF
  without its empty comment extensions, which giflib 5.2.2 misreads.
