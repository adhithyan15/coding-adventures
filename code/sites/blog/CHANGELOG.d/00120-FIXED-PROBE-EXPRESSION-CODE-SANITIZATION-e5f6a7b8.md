- **Security:** Fixed CodeQL `js/bad-code-sanitization` alert (`#327`) in
  `responsive-audit.ts` (`buildProbeExpression`) by validating finite numeric
  options (`Number.isFinite`) and serializing the typed `ProbeOptions` fields
  directly instead of interpolating `JSON.stringify(options)` into JS code, and
  added non-finite / hostile-coercion tests in `responsive-probe.test.ts`.
