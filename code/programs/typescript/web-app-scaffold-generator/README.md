# web-app-scaffold-generator

Scaffold standardized renderer-first TypeScript web apps and Electron wrappers.

## Why

This generator standardizes one architectural rule for frontend work in this
repo:

- every interactive app starts life as a renderer app
- Electron is a wrapper around that renderer, not a second UI codebase
- visualization apps use Lattice for styling so we dogfood the internal stack

That keeps the browser UI, visualization logic, and app state in one place,
while still letting us package the same renderer as a desktop app later.

## Templates

### `visualization`

Creates a browser-first Vite + React app with:

- `src/App.tsx`, `src/main.tsx`, and baseline Lattice styles
- a `vite.config.ts` that compiles `.lattice` to CSS at build time with
  `vite-plugin-lattice`, so no Lattice compiler reaches the browser
- `vite.config.ts` with the correct GitHub Pages base path
- `src/content.ts` (pure page data) with `tests/content.test.ts`, run by Node's
  built-in test runner through `@coding-adventures/test-bootstrap`
  (`tests/resolve-ts.mjs` is generated too); no Vitest, Jest or jsdom
- `BUILD`, `BUILD_windows`, `README.md`, `CHANGELOG.md`, and
  `required_capabilities.json`
- `.github/workflows/deploy-<slug>.yml`

The Pages workflow builds in a `contents: read` job and hands the site over as
an artifact. A second job, the only one with `contents: write`, checks nothing
out and runs no npm: it pushes the site into `<slug>/` on `gh-pages` with plain
`git`, keeping the files already there. It creates the branch on a first
deploy, retries if another writer moved the branch, and fails rather than
overwrite a newer publish of the same directory. No third-party action.

The publishing job runs only on `main`, and both jobs have a time limit. A
re-run keeps the original commit, so before publishing it asks where `main` is
now and fails if `main` has moved; dispatch the workflow from `main` instead.
Every action in the Pages and release workflows is pinned to a full commit SHA.

### `electron-wrapper`

Creates a thin Electron shell around an existing renderer app with:

- `electron/main.ts`
- `electron/tsconfig.json`
- `electron-builder.yml`
- `.github/workflows/release-<tag-prefix>.yml`

The wrapper expects a separate renderer app and packages that app’s built
`dist/` output into `renderer/` during release.

The release workflow installs with `npm ci --ignore-scripts`, so commit a
`package-lock.json` for both the wrapper and the renderer app (the generated
wrapper README gives the command). No package is rebuilt afterwards:
electron-builder downloads the Electron it packages, so Electron's own install
script is not needed. Its actions are pinned to commit SHAs.

The generated Pages workflow holds the shared `gh-pages-deployment` concurrency
group for the whole run, so a slow older build cannot publish after a newer one.

The release workflow runs when a `<tag-prefix>-v*` tag is pushed
(`--tag-prefix` must be kebab-case). Three `contents: read` jobs install
dependencies and build; a last job, the only one with `contents: write`,
downloads the files and publishes them with the runner's preinstalled `gh`.
It uses no third-party action. Re-running it replaces same-named files and
fails if the release is already published and immutable. It also fails, without
touching any release, if there are no files. In file names, each run of
characters other than ASCII letters, digits, `_` and `-` becomes one dot.
The tag must have a digit after `-v`.

`--product-name` and `--app-id` are written as quoted YAML strings and must not
contain line breaks or other control characters.

## Usage

```bash
# Browser-first renderer app
npx tsx src/index.ts code39-visualizer \
  --template visualization \
  --description "Interactive Code 39 barcode visualizer" \
  --pages-slug code39 \
  --package-deps code39,draw-instructions-svg

# Electron wrapper around an existing renderer app
npx tsx src/index.ts code39-desktop \
  --template electron-wrapper \
  --renderer-app code39-visualizer \
  --renderer-package-deps code39,draw-instructions-svg \
  --product-name "Code 39"
```

## Development

```bash
bash BUILD
```
