## Added

- The repository-wide document tests (`v0_compat`, `profile_hardware`, `wxd_checker`) now read the
  contracts at `code/specs/contracts/<c>/<c>.warrant` as well as `code/specs/*.warrant`. A
  misnamed, nested or symlinked document under `contracts/` fails them.
- `EvidenceBindingFile::validate_paths` also accepts a package's own contract,
  `code/specs/contracts/<package>/<package>.warrant`.
