# Changelog

## Unreleased

- Added deterministic selection of the valid checkpoint bank by unsigned generation and mixed-record rank.
- Added opt-in versioned selection after a confirmed predecessor leading-block erase cut.
- Added pure `Choose` for comparing already-admitted bank summaries with the same ordering and refusal rules.
- Added generic `SelectWithLeadingErase` so typed candidate readers share the existing ordered admission and predecessor-erase qualification policy.
