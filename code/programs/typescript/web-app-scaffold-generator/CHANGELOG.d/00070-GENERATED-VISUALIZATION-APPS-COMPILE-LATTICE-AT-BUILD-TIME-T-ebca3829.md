- Generated visualization apps compile Lattice at build time. They import
  `app.lattice` and use `vite-plugin-lattice`, so they no longer ship the Lattice
  lexer, parser and transformer to the browser or emit
  `installLatticeStyles.ts`. `BUILD` files and workflows install the plugin's
  `file:` dependencies leaf to root. Fixed: the generated workflows ran several
  relative `cd` commands in one shell, so the second install failed.
