# nib-web

Interactive browser playground for the Nib language.

It compiles Nib source code to Intel 4004 assembly, binary, and Intel HEX
using the real TypeScript toolchain from this repository, then runs the
generated program inside the TypeScript Intel 4004 simulator.

The UI is styled with Lattice and compiled through the TypeScript
`vite-plugin-lattice` pipeline during Vite dev/build.

## Tests

`npm test` first bundles the test files with `vite.test.config.ts`, then runs the bundle with `node --test` on `dom-env`, because the workspace sources it imports cannot be run by Node's type stripping.

The function coverage gate is 100% on purpose: a new function needs a test that runs it.
