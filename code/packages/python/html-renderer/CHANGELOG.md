# Changelog

All notable changes to the html-renderer package will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed
- Removed the unused `pytest` / `pytest-cov` dev dependencies and `[tool.pytest.ini_options]`
  from `pyproject.toml`. This is a shell package with no tests (0 before, 0 after), so there is
  nothing to port onto `coding_adventures_test_bootstrap` yet; when tests are added they should
  use that harness.

## [0.1.0] - Unreleased

### Added
- Initial package scaffolding with pyproject.toml, src layout, and test structure
