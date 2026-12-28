## Unreleased — Lattice styles are compiled at build time

- `app.lattice` is compiled to CSS by `vite-plugin-lattice` during `vite build`
  and `vite`, instead of in the browser on every page load. The bundle no longer
  contains the Lattice lexer, parser or transformer.
- Removed `src/styles/installLatticeStyles.ts` and the runtime
  `lattice-transpiler` dependency; `BUILD` and the deploy workflow also install
  `vite-plugin-lattice`.
