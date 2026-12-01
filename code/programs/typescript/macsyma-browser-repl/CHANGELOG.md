# Changelog

## 0.2.1

- Deploy to GitHub Pages at `/coding-adventures/macsyma/` via
  `.github/workflows/deploy-macsyma.yml` (PRs build and test only).
- Switch Vite `base` from the absolute `/coding-adventures/macsyma/` to `./` so
  the built artifact is relocatable.
- Add `npm run check:dist`, which fails if `dist/` has root-absolute or missing
  asset URLs.

## 0.2.0

- Add browser File API loading for `.mac` source files.
- Cover file import through the browser REPL tests.

## 0.1.0

- Add a pure TypeScript browser MACSYMA REPL over `macsyma-runtime`.
