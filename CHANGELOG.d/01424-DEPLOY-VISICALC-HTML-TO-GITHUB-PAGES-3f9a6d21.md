### Added

- **Deploy the VisiCalc HTML demo to GitHub Pages.**

Added `.github/workflows/deploy-visicalc.yml`: builds the Rust spreadsheet
engine to WebAssembly (`bundle-wasm-engine.sh`), runs the engine smoke tests and
`verify-infinite.mjs`, verifies the staged site with
`code/scripts/verify_relocatable_bundle.py`, and (on `main` only) publishes
`index.html`, `infinite.html` and `vendor/` to the `visicalc/` gh-pages
subdirectory, preserving siblings, under the shared `gh-pages-deployment`
concurrency group. Pull requests build only. Live at
https://adhithyan15.github.io/coding-adventures/visicalc/ (PF-031).
