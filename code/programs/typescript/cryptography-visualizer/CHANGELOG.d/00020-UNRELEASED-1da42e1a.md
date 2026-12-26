## [Unreleased]

### Security

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.
- `jsdom` `^31.1.0` (was `^25.0.0`) so the test tree resolves
  `parse5` 8.1.1 or later, clearing GHSA-wp8c-jm64-5g84 (high: denial of
  service). Test dependency only. jsdom 31 needs Node `^22.22.2`,
  `^24.15.0` or `>=26`; CI uses 22.23.5.

### Added

- GitHub Pages deployment workflow (`.github/workflows/deploy-crypto.yml`) that builds the app and publishes `dist/` to the `crypto/` subdirectory of the `gh-pages` branch, with a `Live demo` link in the README (https://adhithyan15.github.io/coding-adventures/crypto/)
- Path filters cover the app and every local `file:` dependency in its install chain (`lattice-transpiler`, its lattice/parser/lexer/grammar-tools/cli-builder/state-machine/directed-graph dependencies, `atbash-cipher`, `caesar-cipher`) so changes to any of them redeploy the demo

