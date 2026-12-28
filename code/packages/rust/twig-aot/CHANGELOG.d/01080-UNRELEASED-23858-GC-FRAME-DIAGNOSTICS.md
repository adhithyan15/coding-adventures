## Unreleased — #23858: retained GC frame diagnostics

- Add a Linux x86-64 fixture-emitter example for the helper-string reclamation
  discrepancy, with separate live-byte/freed-count results and bounded integer
  stack-reuse interventions.
- Emit native objects and executables into one new directory without launching
  them; callers can retain complete images before collecting process outcomes.
- Preserve the existing 13-byte regression assertion and collector behavior.
  These diagnostics do not establish coverage, root-region identity or release
  qualification.
