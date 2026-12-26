- `host/web/package.json` pins `jsdom` 31.1.0 (was 25.0.1). Advisory
  GHSA-wp8c-jm64-5g84 (high: denial of service through incorrect
  low-surrogate pairing) covers parse5 7.0.0 - 8.1.0, and jsdom 25.0.1
  depends on `parse5 ^7.1.2`, so the html and webcomponent backends'
  `npm audit --audit-level=high` step failed with no change to this package.
  31.1.0 is the oldest jsdom that requires the fixed `parse5 ^8.1.1`; jsdom
  27.0.1 to 31.0.1 accept vulnerable 8.0.x/8.1.0 releases and would pass only
  because this package has no lockfile. `engines.node` follows jsdom's own
  range, `^22.22.2 || ^24.15.0 || >=26.0.0`; CI uses Node 22.23.5.
