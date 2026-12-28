## Unreleased — BUILD checks that dist carries no Lattice compiler

- After `vite build`, `BUILD` runs `vite-plugin-lattice/check-dist-cli.mjs`,
  which fails if the Lattice compiler is in `dist/`.
