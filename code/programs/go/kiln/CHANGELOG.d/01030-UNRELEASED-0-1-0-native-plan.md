# Native structural planning bootstrap

- Added `kiln plan --root DIR --package REL` for deterministic, unresolved
  structural plans of one `kiln 1` one-off BUILD target.
- Routed BUILD parsing through the shared grammar lexer and parser, and source
  matching through `internal/source`; this slice does not resolve or run tools,
  calculate keys, or fall back to legacy BUILD execution.
- Added the accepted implementation profile in KILN05 and documented the
  supported fields, phases, built-ins, path rules, and explicit refusals.
