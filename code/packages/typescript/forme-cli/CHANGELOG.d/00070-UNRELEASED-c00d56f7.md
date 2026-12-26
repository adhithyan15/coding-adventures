## Unreleased

- `forme deploy` now wires the filesystem adapter's real node-backed port
  (`createNodeFilesystemPort()` from the adapter's `./node` subpath) explicitly
  at the CLI boundary, as the adapter no longer has a built-in filesystem.
- `bootstrap.mjs` now builds a local dependency in a development install when
  one of its `exports` targets points into `./dist/` and it has a `build`
  script (`exportsBuiltOutput`). Node resolves the `import` condition to the
  compiled file, so without a build the site's config failed to load in a
  fresh checkout. `diagram-layout-graph` and `diagram-to-paint`, which the
  products site reaches through `mermaid-diagram-image`, are the first such
  dependencies. Frozen installs already built every package.

- Raise the inline content bundle read bound (`--content-inline-fd`) from
  128 MiB to 384 MiB so a base64-encoded site up to the 256 MiB
  `forme-emit-site-fs` cap can be deployed inline.

- Load explicitly selected `.toml` pipeline configs and discover
  `forme.config.toml` after the canonical executable config names. Reads are
  bounded to the parser's one-MiB contract, require valid UTF-8, reject linked
  or special files, bind stable file identity across the read, and dispatch
  only known extensions. Identity and timestamps use exact bigint metadata;
  Windows performs the potentially blocking open/read in a killable bounded
  helper process. Config-derived terminal output and diagnostics are bounded
  and ASCII-escaped.
- Prove a declarative package-stage pipeline through the real `forme check`
  subprocess, installed-plugin discovery, FM02 resolution, and DAG validation.

- Launch npm's JavaScript CLI directly through the active Node executable on
  Windows, retaining literal argument-vector spawning without a command shell
  so frozen local bootstraps run safely on all supported release platforms.

