# unix-tools

A collection of classic POSIX Unix utilities reimplemented in TypeScript, built on top of the `cli-builder` package from this monorepo.

## Purpose

This package serves as both a practical set of command-line tools and a learning exercise in how real Unix utilities work under the hood. Each tool is implemented as a standalone TypeScript module that uses CLI Builder for argument parsing, so the source code focuses purely on business logic.

## Available Tools

### pwd

Print the absolute pathname of the current working directory.

```bash
npx tsx src/pwd.ts          # logical path (default)
npx tsx src/pwd.ts -P       # physical path (resolve symlinks)
npx tsx src/pwd.ts --help   # show usage
```

## How It Fits in the Stack

```
unix-tools (this package)
  └── cli-builder        (argument parsing, help generation)
       └── state-machine (tokenizer engine)
       └── directed-graph (dependency resolution)
```

Each tool has a corresponding `.json` spec file (e.g., `pwd.json`) that declaratively defines its CLI interface -- flags, arguments, mutual exclusivity groups, and help text. CLI Builder reads the spec and handles all parsing and validation.

## Adding a New Tool

1. Create a JSON spec file (e.g., `ls.json`) describing the CLI interface.
2. Create a TypeScript source file (e.g., `src/ls.ts`) with the business logic.
3. Add a script entry in `package.json`.
4. Update the BUILD file to run the new tool.

### Switched off: chmod, chown, cp, mv, split

These refuse to run (exit 2) until their handling of files is safe; only
`--help` and `--version` work. See #23066. `xargs` refuses `-p`, `-E`, `-L`,
`-P`, `-s` and `-x`, and `grep` refuses `-e` and `-f`, rather than ignore them.

`env` and `xargs` start programs directly, without a shell, so on Windows they
cannot run shell built-ins or `.cmd` files (`xargs` still handles `echo`).

## Reading the command line

A tool takes `Parser` from `src/unix-parser.ts` and reads the result with
`operands(result)` (positional arguments, by their spec ids) and
`flagValues(result)`; `givenFlags(result)` says which flags were typed rather
than defaulted. Do not name the result's fields directly: a misspelled
one once made twelve tools ignore their file arguments (#23043).

`npx tsc --noEmit` type-checks the sources.

## Development

```bash
npm install
npx tsx src/pwd.ts
```
