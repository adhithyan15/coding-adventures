### Fixed — emitted Electron project pins a jsdom with a patched parse5

- The emitted Electron `package.json` pins `jsdom` 31.3.0 instead of 25.0.1.
  jsdom 25 resolves `parse5` 7.x, affected by GHSA-wp8c-jm64-5g84; jsdom 31.3.0
  brings 8.1.1.
- Its `engines.node`, inherited from `mosaic-emit-react`, moves from
  `>=20.19.0` to `^22.22.2 || ^24.15.0 || >=26.0.0`, the range jsdom 31 supports.
