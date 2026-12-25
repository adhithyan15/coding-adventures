# Changelog

## 2026-12-25 (Security: jsdom no longer runs markup scripts in tests)

- vitest defaults jsdom to `runScripts: "dangerously"`, which runs `on*`
  handlers and created `<script>` elements found in the test page. jsdom is not
  a sandbox. The vitest config now sets `"outside-only"`. Test-only; no
  dependency or lockfile change.

## Unreleased

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.
- **Security:** `jsdom` `^31.1.0` (was `^25.0.0`) so the test tree resolves
  `parse5` 8.1.1 or later, clearing GHSA-wp8c-jm64-5g84 (high: denial of
  service). Test dependency only. jsdom 31 needs Node `^22.22.2`,
  `^24.15.0` or `>=26`; CI uses 22.23.5.

## 0.2.1

- Deploy to GitHub Pages at `/coding-adventures/macsyma/` via
  `.github/workflows/deploy-macsyma.yml` (PRs build and test only).
- Switch Vite `base` from the absolute `/coding-adventures/macsyma/` to `./` so
  the built artifact is relocatable.
- CI verifies the built `dist/` with `code/scripts/verify_relocatable_bundle.py`.

## 0.2.0

- Add browser File API loading for `.mac` source files.
- Cover file import through the browser REPL tests.

## 0.1.0

- Add a pure TypeScript browser MACSYMA REPL over `macsyma-runtime`.
