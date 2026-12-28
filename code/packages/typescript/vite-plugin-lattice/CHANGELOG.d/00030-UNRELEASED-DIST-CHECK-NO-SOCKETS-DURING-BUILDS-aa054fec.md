## Unreleased — dist check, no sockets during builds

- Added `check-dist.mjs` and `check-dist-cli.mjs`: app BUILD files run them
  after `vite build` to fail if the Lattice compiler is in `dist/`. They look
  only for Lattice markers, and read only a directory below the working one,
  reached without `..` or a symlink.
- **Security:** the server started during `vite build` sets `hmr: false` and
  `ws: false`, so a build no longer opens a WebSocket port.
- The capability manifest now declares the read of the changed `.lattice` file
  and describes the in-process build server.
- Corrected the docs: production builds inject a `<style>` element from
  JavaScript and do not emit a `.css` file.

