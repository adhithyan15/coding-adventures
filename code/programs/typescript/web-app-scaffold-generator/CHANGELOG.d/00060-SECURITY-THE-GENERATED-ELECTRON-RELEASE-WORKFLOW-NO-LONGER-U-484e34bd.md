- Security: the generated Electron release workflow no longer uses
  `softprops/action-gh-release`. It publishes with the preinstalled `gh` and the
  workflow's own token, in a job that alone has `contents: write` and runs no
  dependency code. Build jobs are `contents: read`, check out without persisting
  credentials, no longer pass a token to `electron-builder`, and receive the
  matrix platform through `env:`. `--tag-prefix` must now be kebab-case, since it
  is spliced into the workflow's file name and tag trigger.
