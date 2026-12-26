### Changed — `Image` reads `source`, not `src` (#23294)

`src` was read by this backend only and no layout used it. The layout
compiler now refuses it with "write `source:`".
