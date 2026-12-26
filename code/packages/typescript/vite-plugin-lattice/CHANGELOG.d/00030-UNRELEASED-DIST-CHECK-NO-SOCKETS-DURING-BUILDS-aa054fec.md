## Unreleased — dist check, no sockets during builds

- Added `check-dist.mjs` and `check-dist-cli.mjs`: app BUILD files run them
  after `vite build` to fail if the Lattice compiler is in `dist/`.
- **Security:** the server started during `vite build` sets `hmr: false` and
  `ws: false`, so a build no longer opens a WebSocket port.
- Corrected the docs: production builds inject a `<style>` element from
  JavaScript and do not emit a `.css` file.
