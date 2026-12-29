## [Unreleased] - Repository manifest drift guard (#24242)

- Add a drift guard that loads every TypeScript `required_capabilities.json` in the
  repository and fails on a pair or target outside the Spec 13 table.
