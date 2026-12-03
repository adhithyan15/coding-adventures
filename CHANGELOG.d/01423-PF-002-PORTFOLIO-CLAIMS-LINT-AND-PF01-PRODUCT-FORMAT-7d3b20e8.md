### Added

- **PF-002: portfolio claims lint and the PF01 `.product` format.**

Adds `code/specs/PF01-product-data-format.md` (the `.product` JSON schema and
the closed status, badge and line vocabularies of PF00) and
`code/scripts/portfolio_claims_lint.py`, which refuses unknown vocabulary,
paths missing from `git ls-files`, non-Live products without limitations,
`Kernel-checked` evidence that is not a `.pif`, and `{{stat:key}}` tokens absent
from `portfolio-stats.json`. Fixtures: one valid and one per failure. Registered as
`code/scripts/portfolio_checks.d/claims-lint.json`, so the `contracts` CI job runs it
without a ci.yml edit. Tests: 27, 99% coverage.
