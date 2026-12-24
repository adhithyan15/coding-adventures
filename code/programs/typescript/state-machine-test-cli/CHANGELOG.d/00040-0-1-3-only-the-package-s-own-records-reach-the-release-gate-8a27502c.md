## 0.1.3 - only the package's own records reach the release gate

- `publish.yml` drops every `lcov.info` record outside the package's `src/`,
  and stops if none are left.
