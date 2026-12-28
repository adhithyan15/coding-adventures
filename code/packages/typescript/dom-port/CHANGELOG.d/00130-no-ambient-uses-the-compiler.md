## Unreleased

- Test hardening (CWE-693): the no-ambient-authority check used regular
  expressions and missed `self.x`, `document['cookie']`, `Function(…)`,
  `from "fs"`, `import()`, timers, `Date.now()`, `Math.random()` and code after
  a `//` or `/*` inside a string. It now parses with the TypeScript compiler
  and allows only local names and listed ECMAScript built-ins.
