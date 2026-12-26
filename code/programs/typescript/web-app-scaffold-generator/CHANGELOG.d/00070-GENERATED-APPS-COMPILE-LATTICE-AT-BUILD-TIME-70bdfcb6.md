## Unreleased — generated apps compile Lattice at build time

- Generated visualization apps import `app.lattice` and compile it with
  `vite-plugin-lattice`. They no longer emit `installLatticeStyles.ts`, depend
  on `lattice-transpiler` at runtime, or ship the Lattice lexer, parser and
  transformer to the browser on every page load.
- BUILD files and workflows install the plugin's `file:` dependencies leaf to
  root.
- Fixed: the generated workflows ran several relative `cd` commands in one
  shell, so the second install failed. Each install now runs in a subshell.
