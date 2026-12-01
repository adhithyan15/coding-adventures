# MACSYMA Browser REPL

Live: <https://adhithyan15.github.io/coding-adventures/macsyma/>

Browser-hosted MACSYMA REPL backed by `@coding-adventures/macsyma-runtime`.

This proves the pure TypeScript symbolic runtime can be bundled into a browser
application without a Python, Rust, server, or WASM dependency.

The editor can also load local `.mac` source files through the browser File API.
Imported files are evaluated by the same in-memory `MacsymaSession`, so history,
bindings, displayed statements, and suppressed statements behave like typed
input.

## Deployment

`.github/workflows/deploy-macsyma.yml` builds, tests and publishes the app to
GitHub Pages under `macsyma/` on every push to `main` that touches the app or
one of its package dependencies. Pull requests build and test only. The build
uses Vite `base: "./"` so every asset URL is relative, and
`npm run check:dist` (`scripts/check-dist-relocatable.mjs`) fails if the built
`dist/` contains a root-absolute or missing asset URL.
