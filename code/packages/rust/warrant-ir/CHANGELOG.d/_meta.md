# Changelog

## Unreleased

- Retained equivalence-artifact generation now rejects graph-reachable
  non-returning or malformed WIR control flow before invoking the specification
  builder. Disconnected dead blocks remain permitted; legacy verdict APIs are
  unchanged.
