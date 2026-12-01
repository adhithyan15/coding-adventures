# Deploy the Unix History Simulator to GitHub Pages

Added `.github/workflows/deploy-unix-history.yml`: builds, tests and checks the
`unix-history-simulator` Vite app (PRs build only; pushes to `main` deploy to
the `unix-history/` gh-pages subdirectory, preserving siblings, under the shared
`gh-pages-deployment` concurrency group). The app gains a `vite.config.ts` with
`base: "./"` and `npm run check:dist`, which verifies the built output has no
root-absolute asset URLs. Live at
https://adhithyan15.github.io/coding-adventures/unix-history/ (PF-032).
