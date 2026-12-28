## Unreleased — plain imports resolve from source (#24083)

- Drop `exports`, whose `import` condition pointed plain Node at
  `dist/index.js`; `main` (`src/index.ts`) is now the only entry, as in the
  sibling `itf` and `upc-a` packages. `barcode-1d` installs this package but
  never builds it, so from a clean checkout its tests failed with
  `ERR_MODULE_NOT_FOUND`. A packed tarball no longer sends Node to `dist/`.

