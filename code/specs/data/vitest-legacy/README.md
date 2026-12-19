# Legacy JavaScript test-tooling inventory

One JSON file per `package.json` that still declares `vitest`, `@vitest/*`,
`jsdom`, `happy-dom`, `@testing-library/*`, `jest`, `ts-jest` or `@types/jest`.
Enforced by `code/scripts/vitest_legacy_policy.py`; design in spec B06b.

The list only shrinks. To migrate a package, move it to
`@coding-adventures/test-bootstrap`, remove the legacy names from its
`package.json`, and `git rm` its file here. Never add a file for a manifest
that is not already listed on the base branch.
