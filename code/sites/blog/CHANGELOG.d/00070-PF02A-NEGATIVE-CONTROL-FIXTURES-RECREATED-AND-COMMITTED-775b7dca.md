- PF02a negative-control fixtures recreated and committed
  (`fixtures/responsive/*/dist/*.html`, plus regenerated `manifest.json` hashes).
  They had been silently git-ignored by the blog's `dist/` rule and were lost;
  `.gitignore` now negates `!fixtures/responsive/*/dist/`. The deploy-blog,
  deploy-products and deploy-root workflows now run
  `responsive-audit.fixtures.test.ts` with the pinned Chrome before the gate, so
  the controls are no longer skipped (NOT_RUN) in CI. Includes the earlier
  Windows path fix (2350e23665f) for fixture directory resolution.
