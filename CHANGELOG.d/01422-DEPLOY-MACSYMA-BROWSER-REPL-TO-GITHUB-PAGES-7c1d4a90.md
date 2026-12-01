### Added

- **Deploy the MACSYMA Browser REPL to GitHub Pages.**

Added `.github/workflows/deploy-macsyma.yml`: builds, tests and checks the
`macsyma-browser-repl` Vite app (PRs build only; pushes to `main` deploy to the
`macsyma/` gh-pages subdirectory, preserving siblings, under the shared
`gh-pages-deployment` concurrency group). The app's Vite `base` is now `./` and
CI verifies the built output with `code/scripts/verify_relocatable_bundle.py`.
Live at https://adhithyan15.github.io/coding-adventures/macsyma/ (PF-030).
