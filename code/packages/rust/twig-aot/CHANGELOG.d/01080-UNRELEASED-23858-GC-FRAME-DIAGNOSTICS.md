## Unreleased — #23858: retained GC frame diagnostics

- Add a Linux x86-64 fixture-emitter example for the helper-string reclamation
  discrepancy, with separate live-byte/freed-count results and bounded integer
  stack-reuse interventions.
- Emit native objects and executables into one new directory without launching
  them; callers can retain complete images before collecting process outcomes.
- Preserve the existing 13-byte regression assertion and collector behavior.
  These diagnostics do not establish coverage, root-region identity or release
  qualification.

- A retained-image Linux observation found helper live bytes/frees of 34/0 versus
  13/2 for the 512-word stack-reuse companion; 32- and 128-word live cases also
  returned 13. This narrows the investigation to stack-layout-sensitive behavior
  without identifying a root or changing the existing assertion.
