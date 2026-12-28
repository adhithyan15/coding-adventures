## Unreleased — locked, script-free bootstrap for deploys

- `bootstrap.mjs` accepts `--required-builds-only` together with `--frozen`:
  `npm ci --ignore-scripts` everywhere, building only the packages that cannot
  be imported without compiled output. Plain `--frozen` is unchanged and still
  builds every package, the project included.
- The blog, root and products deploy workflows use it in every job. Before,
  they ran the development bootstrap (`npm install --package-lock=false`, with
  install scripts), including in the job that holds `contents: write`.
