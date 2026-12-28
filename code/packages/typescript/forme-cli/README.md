# @coding-adventures/forme-cli

The product command driver for Forme. It loads a TypeScript, JavaScript, or
declarative TOML project config, validates the typed DAG, runs the orchestrator,
formats stable diagnostics, and returns documented process exit codes.

The command surface is declared in `forme.cli.json` and parsed by
`@coding-adventures/cli-builder`. The shared parser owns subcommand routing,
flag validation, duplicate detection, fuzzy flag suggestions, help, and version
output; the Forme package only dispatches the validated result to product
behavior.

```bash
forme check
forme build
forme run # FM03-compatible alias for build
forme build --reproducible
forme build --report dist/.forme-build-report.json
forme build --deploy-input .forme/deploy-input
forme deploy --manifest .forme/deploy-input/deploy-manifest.json \
  --content-dir .forme/deploy-input/content --target fs --target-config deploy.fs.json --dry-run
forme install ../my-forme-plugin
forme clean
forme watch
forme watch --port 4321 --debounce 100
forme build --config pipelines/site.ts
forme check --config forme.config.toml
forme build --help
```

The default config search checks `forme.config.ts`, `.mts`, `.js`, `.mjs`, then
`forme.config.toml` in the current directory. The executable forms retain
canonical precedence when more than one default exists. Relative stage paths execute from the config's
directory, so the same project behaves consistently whether the CLI is invoked
inside a monorepo, through an npm script, or from an installed external
project.

## Commands

- `build` validates the config and DAG, runs the pipeline once, and prints the
  stable output names and build ID. `--reproducible` overrides the config for
  that invocation without mutating the imported value. `--report` writes a
  deterministic JSON summary of per-stage cache statistics and revisions,
  prior-run input changes, output manifests, and per-file hashes without
  duplicating artifact bytes. Nested output keys are canonicalized, so an
  unchanged artifact has the same report representation whether its stage ran
  or restored a checkpoint. When
  `settings.cacheDir` is configured, unchanged capability-free downstream
  invocations are restored across separate CLI processes from a
  containment-checked filesystem cache beneath the project root.
  `--deploy-input DIR` collision-checks and merges named in-memory `dist-tree`
  outputs into one strict deploy manifest plus canonical digest store beneath
  the project. The manifest is written last.
- `deploy` loads no project config. CLI Builder requires one manifest, exactly
  one directory/canonical-bundle/regular-file-descriptor inline content store, one `fs` or
  `github-pages` target, and one strict target-config JSON file. Dry-run
  preflights all content and uses write-free target inspection; it rejects
  `--report`. GitHub publication accepts only `GITHUB_TOKEN`; its GET-only
  dry-run boundary uses that token when available and otherwise stays
  anonymous. It supports an explicit identity-bound
  one-time ownership bootstrap for legacy Pages content. Once that deployment
  owner exists, retaining the bootstrap flag is a validated no-op even after
  later publications legitimately change its owned path or digest set.
- `install <PACKAGE>` loads the selected project config, snapshots one bounded
  local plugin directory, loads the user trust store, and requires an
  interactive grant-or-deny decision for every declared capability. A complete
  side-effect-free preflight runs before prompting; capability templates use
  the runtime's configured storage/cache roots. The escaped prompt includes the
  plugin identity, trust tier, each manifest reason, and a sensitive marker for
  broad authority. Required grants have no default;
  optional grants default to deny. The reviewed snapshot and manifest-bound
  grants are atomically published beneath the current project's
  `forme-plugins/` root. Package-supplied `grants.toml`, links, special files,
  oversized trees, changing file identities, and unsafe install roots are
  rejected. Windows additionally requires the native verifier to prove the
  install root and any existing target tree exclude reparse points and
  untrusted write authority.
- Configs containing plugin `StageRef`s discover only the current project's
  installed `forme-plugins/` root, load its manifest-bound grants, and launch
  lazily through the current platform's native sandbox. Node uses the current
  trusted executable; Deno, Bun, and Python use explicit absolute executable
  and distribution-root pairs from `settings.pluginRuntimes`. Rust plugins use
  their exact installed `binary` entry. The host exposes contained bounded
  project storage and grant-mediated network, environment, and broad user
  filesystem adapters, but host-owned plugin installation and cache roots stay
  hidden and inaccessible through every adapter; shell execution remains
  forbidden. Storage watches stay live through the same contained adapter and
  are closed when their plugin run ends. Direct-import-only configs create no
  plugin host or subprocess.
- `check` performs config-schema, capability, wiring, kind, and output
  validation without invoking a stage or writing output.
- `clean` validates the pipeline, then removes its configured cache directory
  and `outDir` values only from stages that produce `DeployArtifact`. Targets
  must be descendants of the project directory; project-root and outside
  deletion is refused.
- `watch` runs the real pipeline once, serves successful `DeployArtifact`
  outputs from memory on loopback, and coalesces authored project changes into
  rebuilds. Browsers reconnect to the live-reload event stream automatically.
  A failed rebuild reports diagnostics while the server keeps the last good
  output available. Generated output, cache, `node_modules`, and `.git` trees
  are excluded from filesystem notifications. Filesystem sources publish
  explicit external-state revisions into the cross-process revision ledger,
  exact affected scheduling restores untouched capability-free stages, and
  replay-capable filesystem emitters reconstruct missing output trees from
  validated artifacts. Legacy sources and capability-bearing stages without
  an explicit replay hook still execute conservatively.

`--config` is a global option and can be written before or after a command.
`build` also accepts the `run` alias. Help and version output are generated
from the same checked-in CLI Builder specification used for parsing, so the
documented command surface cannot drift into a second hand-written parser.

Exit codes are `0` for success, `1` for a completed but unsuccessful pipeline,
`2` for usage/configuration/I/O failures, and `130` for cooperative SIGINT
cancellation. Diagnostics use `forme: CODE: message` on stderr and never rely
on exception stacks for expected failures.

TypeScript and JavaScript configs are executable modules. The CLI treats the
selected project config as trusted code, matching FM03's direct-import host; it
does not claim to sandbox config evaluation. TOML configs are bounded UTF-8
data parsed through the closed FM03 schema; package stage names lower to
`StageRef`s and follow the same installed-plugin resolution path. Unknown file
extensions are rejected. Installed plugin stages are separate verified
snapshots and always require an attested native sandbox.

## Repository bootstrap helper

The `forme-local-bootstrap` companion is repository plumbing for local
`file:` dependencies. It discovers those dependencies across npm manifest
fields, rejects cycles, sorts siblings by package name, and installs them
leaf-first. Bootstrap installs use npm's legacy peer-dependency mode so npm 10
does not fail while resolving unrelated development-tool peers in the local
package graph. Published consumers use normal package-manager installation and
do not need this helper.

Pass `--frozen` in release automation to require every discovered local
package's committed lockfile. Frozen bootstrap runs `npm ci` with dependency
lifecycle scripts disabled, then invokes each package's reviewed build script
explicitly in the same leaf-first order. This keeps generated local-package
artifacts available without turning install-time hooks into an ambient code
execution surface.

Add `--required-builds-only` (only valid with `--frozen`) to keep the locked,
script-free install but build only the packages that cannot be imported without
their compiled output, as a development bootstrap does. The project's own build
is not run. The blog, root and products deploy workflows use
`npm run bootstrap -- --frozen --required-builds-only`, including in the job
that holds the write token.
