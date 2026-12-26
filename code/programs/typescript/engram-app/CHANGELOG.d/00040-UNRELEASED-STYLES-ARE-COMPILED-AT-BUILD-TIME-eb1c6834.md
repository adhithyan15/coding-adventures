## [Unreleased] - Styles are compiled at build time

- `app.lattice` is compiled by `vite-plugin-lattice` during the build and shipped
  as a linked `.css` file, byte-identical to what was compiled on every page load
  before. `installLatticeStyles.ts` is gone.
- Removed the runtime dependencies on the Lattice compiler chain
  (`lattice-transpiler`, `lattice-ast-to-css`, `lattice-parser`, `lattice-lexer`,
  `parser`, `lexer`, `grammar-tools`, `state-machine`, `directed-graph`).
- `BUILD` installs the plugin and runs `check-dist`.

