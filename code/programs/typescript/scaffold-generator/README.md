# scaffold-generator (TypeScript)

Generate CI-ready package scaffolding for the coding-adventures monorepo.

## What It Does

This CLI tool generates correctly-structured, CI-ready package directories
for the package ecosystems currently scaffolded in the repo: Python, Go,
Ruby, TypeScript, Rust, Elixir, Perl, Lua, Swift, Haskell, OCaml, C#, and F#.

It is powered by [cli-builder](../../../packages/typescript/cli-builder/) --
the entire command-line interface is defined in a JSON spec file, and this
program contains only the business logic.

Generated Haskell libraries include a schema-v1
`required_capabilities.json` with an explicit pure-computation profile and a
package identity derived from the on-disk directory.

Generated OCaml libraries and programs match the shared OCAML02 golden trees,
with exact direct opam/Dune metadata, Alcotest, formatting and coverage
commands, local dependency pins whose checksum exception is scoped to worktree
ingestion, and schema-v1 capability profiles.
Transitive opam-repository/switch locking remains a separate CI-toolchain gate.

## Why It Exists

The lessons.md file documents 12+ recurring categories of CI failures caused
by agents hand-crafting packages inconsistently:

- Missing BUILD files
- TypeScript `main` pointing to `dist/` instead of `src/`
- Missing transitive dependency installs in BUILD files
- Ruby require ordering (deps before own modules)
- Rust workspace Cargo.toml not updated

This tool incrementally eliminates those failures as each language template
completes the scaffold contract. Remaining cross-template exceptions are
tracked in the parity backlog.

## Usage

```bash
# Generate a library package for all supported scaffold languages
npx tsx src/index.ts my-package --description "My awesome package" --layer 5

# Generate for a specific language
npx tsx src/index.ts my-package -l typescript --description "TS only"

# Generate a program (goes in code/programs/ instead of code/packages/)
npx tsx src/index.ts my-tool -t program -l go

# Generate an OCaml library or program
npx tsx src/index.ts my-package -l ocaml --description "Pure OCaml logic"
npx tsx src/index.ts my-tool -t program -l ocaml

# Generate a .NET package
npx tsx src/index.ts graph -l csharp --description "Undirected graph"
npx tsx src/index.ts graph -l fsharp --description "Undirected graph"

# Specify dependencies
npx tsx src/index.ts my-package -d logic-gates,arithmetic

# Dry run (see what would be generated without writing files)
npx tsx src/index.ts my-package --dry-run
```

## Dependencies

- [@coding-adventures/cli-builder](../../../packages/typescript/cli-builder/) -- Declarative CLI argument parsing

## Development

```bash
# Run tests
bash BUILD
```

The generated TypeScript packages run on Node's built-in test runner with
`@coding-adventures/test-bootstrap` and enforce an 80% line coverage threshold
in their `npm test` script (no Vitest or Jest), and the C#/F# templates run `dotnet test` with Coverlet
and an 80% line threshold by default.
