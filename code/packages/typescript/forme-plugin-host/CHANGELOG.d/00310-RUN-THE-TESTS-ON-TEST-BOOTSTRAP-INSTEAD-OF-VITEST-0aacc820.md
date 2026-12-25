- Run the tests on `@coding-adventures/test-bootstrap` (`node --test`) instead
  of Vitest. Spies became plain fakes, with fault tests for the mediator's
  injected backends. New `tests/cwe.test.ts` covers the wire protocol,
  capability mediation and discovery (CWE-20, 22, 59, 400, 601, 674, 770, 862,
  918, 1321).
