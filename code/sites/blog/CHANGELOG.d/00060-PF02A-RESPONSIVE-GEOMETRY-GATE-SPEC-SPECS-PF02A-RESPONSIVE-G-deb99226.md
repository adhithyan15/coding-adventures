- PF02a responsive geometry gate ([spec](../../specs/PF02a-responsive-geometry-gate.md),
  first slice of PF02, #21037): `responsive-audit-core.ts` (pure route inventory
  with sha256 per page, Forme deploy-manifest reconciliation, the single
  `FINDING_POLICY` blocking table, `PASS`/`FAIL`/`INCOMPLETE` verdict, bounds,
  size-bounded report), `responsive-probe.ts` (in-page measurement, including
  attribution of overflow to elements and text runs, clipped content, scroll
  regions, rendered text size, viewport meta, missing stylesheets, image
  distortion) and `responsive-audit.ts` (Playwright boundary that serves only
  audited files, aborts and records every other request, runs JavaScript-disabled
  at 320/360/390/768/1280 px, writes a JSON report). Run with
  `npm run quality:responsive`.
