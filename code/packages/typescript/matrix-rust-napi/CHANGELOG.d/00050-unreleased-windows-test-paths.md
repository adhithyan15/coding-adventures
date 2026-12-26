## [Unreleased] - Windows test paths

### Fixed

- The CWE-427 search-path tests build their expected and planted paths with `node:path`, so they hold on Windows, where `addonCandidates` answers with a drive letter and backslashes. Test-only; no source change.
