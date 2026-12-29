## [Unreleased] - Device detectors: bounded work on hostile strings (#24092)

### Fixed
- A link directive repeating one library no longer copies the whole string per
  match (about ten seconds for 1 MB). Distinct pairs are collected first and
  evidence is only built for a new finding.
- Evidence is escaped and cut to 120 characters, so source text cannot forge
  report lines.
