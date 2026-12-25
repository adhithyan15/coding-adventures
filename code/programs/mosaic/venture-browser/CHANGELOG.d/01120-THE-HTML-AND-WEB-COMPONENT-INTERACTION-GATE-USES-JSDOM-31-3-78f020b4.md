- The HTML and Web Component interaction gate uses `jsdom` 31.3.0 (was 25.0.1).
  `jsdom` 25 pulled in `parse5` 7.x, which has a high-severity advisory
  (GHSA-wp8c-jm64-5g84, a denial of service through incorrect low-surrogate
  pairing). The gate's `npm audit --audit-level=high` failed, failing the
  Venture backend matrix on Linux and Windows (#22437). `jsdom` 31.3.0 depends
  on `parse5` ^8.1.1, past the advisory's range. It needs Node ^22.22.2, and CI
  pins 22.23.5. Both web backends' interaction tests pass and `npm audit`
  reports no vulnerabilities. `jsdom` is test-only and is to be replaced by an
  injected DOM interface and a DOM of our own (UI92).
  Meanwhile #22502 pinned 31.1.0 on main for the same advisory. This keeps
  31.3.0, the newer release, which needs the same `parse5` ^8.1.1 and the same
  Node range, so `engines.node` stays as #22502 set it.
