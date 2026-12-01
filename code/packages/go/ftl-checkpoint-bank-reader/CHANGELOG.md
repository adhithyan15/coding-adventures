# Changelog

## Unreleased

- Added raw versioned checkpoint-frame reads that share the existing physical fragment admission.
- Added a bounded single-bank reader that binds its FTLC fragments, authority page, and mixed-sequence checkpoint boundary.
- Added versioned bank reads that expose predecessor evidence only after the checkpoint has been fully validated.
