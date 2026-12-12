# Changelog

- Added validated fixed-width frame admission and restoration for callers that
  already established family validity and committed provenance.
- Added immutable mixed FTLM/FTLE sequence admission using canonical frames,
  typed shape and ordering refusals, and exact duplicate recognition.
- Added checkpoint restoration of an exact last mixed record, preserving the
  existing duplicate, conflict, successor, and codec-validation rules.
- Added overflow-safe retrieval of the next mixed metadata sequence.
