## 0.1.1 - coverage for the release gate

- `npm test` now also writes `lcov.info`, which `publish.yml` hands to the
  release gate's judge in place of the package's (removed) vitest run.
