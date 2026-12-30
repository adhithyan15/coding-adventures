### Added - verify downloadable macOS Button developer previews

Packages the generated Apple Silicon Button pilot as a versioned app ZIP.
A fresh macOS runner verifies the archive, bundle seal, source identity and
packaged catalogue before an operator-dispatched run on main creates a draft
GitHub prerelease. See #24368.

Local verification is data-only and accepts an externally captured archive
SHA-256 before extraction. The controlled release workflow runs the fixed-path
catalogue probe only after this validation succeeds.
