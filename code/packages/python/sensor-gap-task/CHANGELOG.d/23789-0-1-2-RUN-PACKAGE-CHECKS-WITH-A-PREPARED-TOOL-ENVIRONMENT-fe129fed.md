## 0.1.2 — run package checks with a prepared tool environment

- Provision a package-owned virtual environment for pytest-cov and Ruff so CI
  does not depend on ambient Python tools or another package's environment.
