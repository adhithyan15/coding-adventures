# Deploy the MACSYMA Browser REPL to GitHub Pages

Added `.github/workflows/deploy-macsyma.yml`: builds, tests and checks the
`macsyma-browser-repl` Vite app (PRs build only; pushes to `main` deploy to the
`macsyma/` gh-pages subdirectory, preserving siblings, under the shared
`gh-pages-deployment` concurrency group). The app's Vite `base` is now `./` and
`npm run check:dist` verifies the built output has no root-absolute asset URLs.
Live at https://adhithyan15.github.io/coding-adventures/macsyma/ (PF-030).
