# TF01b — TypeScript Test Bootstrap CLI Runner via cli-builder

**Parent:** [TF00](TF00-portable-test-framework.md), [TF01](TF01-bootstrap-harness.md), [TF01a](TF01a-typescript-test-bootstrap.md), [VER00 §7.1](VER00-verified-shipping-program.md).

This specification defines the `test-bootstrap` command. Since VER38 section 9.4
(owner decisions P23, P24) it is its own composition package,
`code/packages/typescript/test-bootstrap-cli`; the library
`@coding-adventures/test-bootstrap` has no command and no dependencies.

It delivers **VER-P030**: a CLI test runner supporting self-corpus execution, standalone test file execution, deterministic PRNG seeding, fault-injected sabotage verification and fail-closed exit codes with zero external third-party dependencies.

---

## 1. Architecture and Design

```text
bin/cli.mjs ─► src/cli.host.ts ─► src/cli.ts ─► @coding-adventures/test-bootstrap
               grants and          plan()        (TFV, corpus, harness)
               adapters            execute()
                                      │
                                      └──────► @coding-adventures/cli-builder
                                               (core entry: no file access)
```

`cli.host.ts` is the only source file that touches the host. It builds four
ports (`TapOut`, `Reporter`, `TextReader`, `TestRunner`; in-package mirrors of
the VER38 contracts) and `cli.ts` receives them.

---

## 2. Declarative CLI Specification

The CLI is defined declaratively using `CliSpec`:

- **Name**: `test-bootstrap`
- **Version**: `0.2.0`
- **Parsing Mode**: `gnu` (standard GNU-style option processing with `--` operand delimiter)
- **Builtin Flags**:
  - `help`: `true` (auto-generates standard help text via `HelpGenerator`)
  - `version`: `true` (auto-generates `--version` output)

### 2.1 Flags

| Flag ID | Short | Long | Type | Default | Description |
|---|---|---|---|---|---|
| `seed` | `-s` | `--seed` | `integer` | `0` | Deterministic PRNG seed for execution order and generation |
| `sabotage` | | `--sabotage` | `enum` | `"none"` | Fault-injection sabotage mode (`none`, `always-pass`, `never-pass`, `invert`, `timeout`, `crash`) |
| `reporter` | `-r` | `--reporter` | `enum` | `"tap"` | Output reporter format (`tap`, `spec`, `summary`) |
| `filter` | `-f` | `--filter` | `string` | `null` | Not supported: any use is a usage error |
| `bail` | `-b` | `--bail` | `boolean` | `false` | Stop execution immediately on the first test failure |
| `timeout` | `-t` | `--timeout` | `integer` | `5000` | Per-test execution timeout in milliseconds |
| `self-corpus` | | `--self-corpus` | `boolean` | `false` | Force execution of canonical `test-bootstrap-v1` self-corpus |

### 2.2 Positional Arguments

| Argument ID | Type | Variadic | Description |
|---|---|---|---|
| `files` | `string` | `true` (0 or more) | Paths of test files to execute (`.js`, `.ts`, `.mjs`, `.mts`, `.cjs`, `.cts`; full path only `A-Z a-z 0-9 . _ - @ + = , ~`, space and separators) |

---

## 3. Execution Semantics

1. **Argument Parsing**:
   - `Parser` and `SpecLoader` from `cli-builder`'s core entry read the spec of
     section 2 and the arguments.
   - Help or version, as the only argument: the text goes to `stdout`, exit `0`.
     Beside anything else it is a usage error, as is any `--filter`.
   - Parse errors: one `problem:` line each on `stderr`, exit `2`.

2. **Target Dispatch**:
   - With `--self-corpus`, or with no files: the TFV v1 self-corpus
     (`buildSelfCorpusSuite`). `--self-corpus` with files is a usage error,
     and so is `--` with no file after it.
     When `TF_CORPUS` is set it is the only corpus read, and a missing one
     fails. Otherwise the corpus is the first of: the one beside the checkout,
     `specs/...` and `code/specs/...` under the working directory. A corpus
     with no cases fails.
   - With files: `node --experimental-strip-types --test` on them, by absolute
     path, with an **empty environment** (VER38 section 9.4), a 10 minute limit
     and 16 MiB of output per stream. `--sabotage never-pass` adds the preload;
     no other mode applies to files.
   - Put files after `--` in scripts. A path with any other character than
     those listed in section 2 is a usage error, because `node --test` reads it
     as a glob.
   - The exit status is the only verdict. Child output is untrusted (terminal
     escapes, `::` commands, forged TAP) and must not be parsed for one.
   - A status of `0` is believed only if every file completed (passed or failed)
     at least one test. A second reporter counts the per-file `test:summary`
     events; a file that is empty, holds only skip or todo tests, or whose
     process ended early (`process.exit`, `process.reallyExit`) exits `1`. This
     guards against accident, not against a test that forges its report.
   - `--reporter`, `--bail` and `--timeout` are accepted and have no
     effect. The seed orders the self-corpus and does not reach test files.

3. **Closed Exit Codes**:
   - `0`: All tests passed.
   - `1`: A test failed, sabotage was caught, or the run could not be made (a
     missing file, a runner that did not start or was ended by a signal, a file
     that completed no test, or a failed write to `stdout` or `stderr`).
   - `2`: Invalid CLI invocation.
   - A test run that finishes passes the runner's own status through.

---

## 4. Dependencies & Build-Tool Contracts

- Runtime dependencies are in-repository only: `cli-builder` (and its
  `directed-graph`, `state-machine`) and `test-bootstrap`. No `*-contracts`
  package (KILN22 P27).
- `bin/resolve-ts.mjs` lets Node load the dependencies that ship TypeScript
  sources.
- `required_capabilities.json` of the package declares what the host file does.
