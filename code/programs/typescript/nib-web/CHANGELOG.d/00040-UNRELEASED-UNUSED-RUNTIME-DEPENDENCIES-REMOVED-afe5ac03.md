## [Unreleased] - Unused runtime dependencies removed

- Removed `lattice-ast-to-css`, `lattice-lexer`, `lattice-parser` and
  `lattice-transpiler` from the runtime dependencies. The stylesheet is compiled
  at build time, and `vite-plugin-lattice` brings the compiler itself.

