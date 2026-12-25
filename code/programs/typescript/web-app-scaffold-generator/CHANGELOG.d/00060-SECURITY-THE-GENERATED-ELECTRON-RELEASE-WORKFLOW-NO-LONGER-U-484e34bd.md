- Security: the generated Electron release workflow no longer uses
  `softprops/action-gh-release`. It publishes with the preinstalled `gh` and the
  workflow's own token, in a job that alone has `contents: write` and runs no
  dependency code. Build jobs are `contents: read`, check out without persisting
  credentials, no longer pass a token to `electron-builder`, and receive the
  matrix platform through `env:`. `--tag-prefix` must now be kebab-case, since it
  is spliced into the workflow's file name and tag trigger.
  The workflow triggers on `<prefix>-v[0-9]*`, so `code39` no longer matches
  `code39-visualizer` tags; it fails without publishing when there are no files; and asset
  names are reduced to characters GitHub does not rename. `--product-name` and
  `--app-id` are quoted in `electron-builder.yml` and may not contain control
  characters, which previously let a value add build hooks.
