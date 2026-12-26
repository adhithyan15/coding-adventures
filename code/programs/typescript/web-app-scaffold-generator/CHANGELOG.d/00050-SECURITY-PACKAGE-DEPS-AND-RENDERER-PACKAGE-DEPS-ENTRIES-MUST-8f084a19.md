- Security: `--package-deps` and `--renderer-package-deps` entries must be
  kebab-case, like `name`. They are spliced into BUILD shell lines, package.json
  `file:` paths and workflow YAML, so values such as `a; rm -rf ~` or `../x`
  are refused before anything is written.

