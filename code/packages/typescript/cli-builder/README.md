# @coding-adventures/cli-builder

A declarative CLI argument parsing library driven by directed graphs and state machines.

Write a JSON spec file describing your CLI's structure. CLI Builder handles all
parsing, validation, help generation, and error messaging at runtime. You focus
entirely on what your tool does.

## CLI Builder in action: head and wc

The repository's [Unix tools](../../../programs/typescript/unix-tools/) include
56 command specifications and their TypeScript implementations. Start with
`head`: its JSON contract defines the interface, CLI Builder parses and
validates the arguments, and the command's own code selects the output lines.

### Set up the source checkout

These examples run from this repository. Package publication is being prepared.
The commands and output below were checked with Node 22.23.5 on Linux.

From the repository root, install the locked dependencies in dependency order:

```bash
npm ci --ignore-scripts --prefix code/packages/typescript/directed-graph
npm ci --ignore-scripts --prefix code/packages/typescript/state-machine
npm ci --ignore-scripts --prefix code/packages/typescript/cli-builder
npm ci --ignore-scripts --prefix code/programs/typescript/unix-tools
cd code/programs/typescript/unix-tools
```

`tsx` is installed by that last package. `--no-install` in the commands below
uses the installed tool instead of downloading a new one.

### The contract and the implementation

The `--lines` option in
[`head.json`](../../../programs/typescript/unix-tools/head.json) is declared as:

```json
{
  "id": "lines",
  "short": "n",
  "long": "lines",
  "description": "Print the first NUM lines instead of the first 10",
  "type": "integer",
  "default": 10,
  "value_name": "NUM"
}
```

That is one flag definition from the complete spec. In
[`src/head.ts`](../../../programs/typescript/unix-tools/src/head.ts), the parser
is called with the spec path and the actual command-line arguments:

```typescript
const parser = new Parser(SPEC_FILE, process.argv);
result = parser.parse();
```

For `-n 2`, the result contains `flags["lines"] === 2`. CLI Builder handles the
integer conversion and the default. The `head` implementation handles reading
input and selecting lines:

```text
head.json + argv → CLI Builder → parsed flags → head's line-selection code
```

### Run a successful command

```bash
printf 'alpha\nbeta\ngamma\n' | npx --no-install tsx src/head.ts -n 2
```

Standard output:

```text
alpha
beta
```

The command exits with status `0`. Change `2` to `1` to print only `alpha`.

### Generate help from the same contract

```bash
npx --no-install tsx src/head.ts --help
```

The command exits with status `0`. Its generated help includes:

```text
USAGE
  head [OPTIONS] [FILE...]

DESCRIPTION
  Output the first part of files. Print the first 10 lines of each FILE to standard output. With more than one FILE, precede each with a header giving the file name.

OPTIONS
  -n, --lines <NUM>        Print the first NUM lines instead of the first 10 [default: 10]
  -c, --bytes <NUM>        Print the first NUM bytes of each file
```

The remaining help lists the other options, positional files and built-in
help/version flags. Editing a flag description in the JSON changes the help
without editing the command's line-selection code.

### See an argument error

```bash
npx --no-install tsx src/head.ts --bogus
```

Standard error:

```text
head: Unknown flag at argument 1 (name not shown; 7 characters)
```

The command exits with status `1`. CLI Builder reports the unknown flag; the
`head` wrapper formats that error and selects the process exit status.

### Use another consumer: wc

[`wc.json`](../../../programs/typescript/unix-tools/wc.json) and
[`src/wc.ts`](../../../programs/typescript/unix-tools/src/wc.ts) use the same
parser to count lines instead of selecting them:

```bash
printf 'alpha\nbeta\ngamma\n' | npx --no-install tsx src/wc.ts -l
```

Standard output (the count has a leading space):

```text
 3
```

The command exits with status `0`. The JSON contracts, generated help and
validation are reusable; each tool supplies its own behavior. These examples
exercise the TypeScript `head` and `wc` paths. For the rest of the parser API,
continue with the quick start below and the linked specification.

---

## Where This Fits in the Stack

```
Layer N    Your CLI Tool
           ↑ uses
Layer N-1  @coding-adventures/cli-builder   ← this package
           ↑ uses
Layer 7    @coding-adventures/state-machine (DFA, ModalStateMachine)
           ↑ uses
Layer 5    @coding-adventures/directed-graph (Graph, hasCycle, transitiveClosure)
```

CLI Builder is built on the formal automata and directed graph libraries already
in this repository:

- **`DirectedGraph`** drives command routing (G_cmd) and flag dependency
  validation (G_flag). Cycle detection on G_flag catches circular `requires`
  dependencies at load time.
  The flag graph is made by an injected factory (`RequiresGraphFactory`,
  default `new Graph(options)`), and typed by the narrow `RequiresGraph`
  interface rather than the `Graph` class, so tests can run it under the
  directed-graph test kit, which shatters everything the graph's contract
  leaves unspecified.

- **`ModalStateMachine`** tracks parse mode token-by-token: `SCANNING`,
  `FLAG_VALUE`, and `END_OF_FLAGS`. The mode switches let the parser handle
  `--output file.txt` (where `file.txt` is a flag value, not a positional
  argument) correctly.

---

## The Core Insight

A CLI tool's valid syntax forms a **directed graph**. Consider `git remote add
origin <url>`: the user navigates from the root `git` node → `remote` node →
`add` node, then provides two positional arguments. Invalid input = a token with
no matching edge from the current node.

Flag constraints form a **second directed graph** layered on top: edges for
`requires` (A requires B) and conflict detection (A conflicts with B).

The state machine describes **how parsing proceeds** token-by-token: after `--output`,
the next token is a value; after `--`, everything is positional.

---

## Quick Start

### 1. Write a spec file (`my-tool.json`)

```json
{
  "cli_builder_spec_version": "1.0",
  "name": "my-tool",
  "description": "Does something useful",
  "version": "1.0.0",
  "flags": [
    {
      "id": "verbose",
      "short": "v",
      "long": "verbose",
      "description": "Enable verbose output",
      "type": "boolean"
    },
    {
      "id": "output",
      "short": "o",
      "long": "output",
      "description": "Output file path",
      "type": "path",
      "value_name": "FILE"
    }
  ],
  "arguments": [
    {
      "id": "input",
      "name": "INPUT",
      "description": "Input file",
      "type": "file",
      "required": true
    }
  ]
}
```

### 2. Parse in your program

```typescript
import { Parser } from "@coding-adventures/cli-builder";

const parser = new Parser("./my-tool.json", process.argv);
const result = parser.parse();

if ("text" in result) {
  // HelpResult: user passed --help or -h
  process.stdout.write(result.text + "\n");
  process.exit(0);
}

if ("version" in result && !("flags" in result)) {
  // VersionResult: user passed --version
  process.stdout.write(result.version + "\n");
  process.exit(0);
}

// ParseResult: normal invocation
const { flags, arguments: args } = result;
console.log("verbose:", flags["verbose"]);   // true or false
console.log("output:", flags["output"]);     // string or null
console.log("input:", args["input"]);        // string
```

### 3. Handle errors

No `message` contains a value the person typed: it is in the error's `value`
field, raw, so escape it (`escapeText`) before showing or logging it, and do
not log it at all if it can be a secret. An unknown flag is named only as far
as is safe, since a mistyped flag often has a value stuck to it:

| Typed | Message |
|---|---|
| `-Phunter2` | `Unknown flag '-P'` |
| `--pasword=hunter2` | `Unknown flag '--pasword'` |
| `--pasword` | `Unknown flag '--pasword'. Did you mean '--password'?` |
| `--passwordhunter2` | `Unknown flag at argument 1 (name not shown; 17 characters)` |

An unknown command that follows an unknown flag is not quoted either.
At most 16 errors are reported; `ParseErrors.truncated` says there were more.

```typescript
import { ParseErrors, SpecError } from "@coding-adventures/cli-builder";

try {
  const result = parser.parse();
  // ...
} catch (e) {
  if (e instanceof ParseErrors) {
    // User made mistakes — show all errors at once
    for (const err of e.errors) {
      console.error(`[${err.errorType}] ${err.message}`);
      if (err.suggestion) console.error(`  Hint: ${err.suggestion}`);
    }
    process.exit(1);
  }
  if (e instanceof SpecError) {
    // Bug in the spec file — fatal
    console.error("Invalid spec:", e.message);
    process.exit(2);
  }
}
```

---

## Spec Format Reference

The spec file is a UTF-8 JSON document. See `code/specs/cli-builder-spec.md`
for the full specification.

### Top-Level Fields

| Field | Required | Description |
|---|---|---|
| `cli_builder_spec_version` | yes | Must be `"1.0"` |
| `name` | yes | Program name (`"git"`, `"ls"`) |
| `description` | yes | One-line description shown in help |
| `version` | no | If present, `--version` auto-enabled |
| `parsing_mode` | no | `gnu` (default), `posix`, `subcommand_first`, `traditional` |
| `builtin_flags` | no | `{"help": true, "version": true}` |
| `global_flags` | no | Flags valid at every nesting level |
| `flags` | no | Flags valid only at root level |
| `arguments` | no | Positional arguments at root level |
| `commands` | no | Subcommands (recursive) |
| `mutually_exclusive_groups` | no | Groups of mutually exclusive flags |

### Flag Fields

| Field | Required | Description |
|---|---|---|
| `id` | yes | Unique identifier within scope |
| `short` | one of | Single character: `"v"` → `-v` |
| `long` | one of | Word: `"verbose"` → `--verbose` |
| `long_aliases` | no | Other `--` spellings of `long`, written without the dashes |
| `single_dash_long` | one of | Multi-char with single dash: `"classpath"` → `-classpath` |
| `description` | yes | Help text |
| `type` | yes | `boolean`, `count`, `string`, `integer`, `float`, `path`, `file`, `directory`, `enum` |
| `required` | no | Default: `false` |
| `default` | no | Value when absent |
| `value_name` | no | Display name in help: `--output <FILE>` |
| `enum_values` | when enum | List of valid string values |
| `conflicts_with` | no | IDs of conflicting flags |
| `requires` | no | IDs of required dependencies (transitive) |
| `required_unless` | no | Required unless one of these IDs is present |
| `repeatable` | no | If true, may appear multiple times → array result (a `count` flag stays one number) |

### Specs the loader refuses

Besides the structural rules in the specification, loading throws `SpecError` when:

- two flags of one effective scope share an id or a spelling (short, long, long
  alias, `single_dash_long`), built-in `--help` / `--version` included;
- an id, long name, long alias or command name is `__proto__`, `prototype` or
  `constructor`;
- `requires` has a cycle, a flag requiring itself and a cycle among global flags
  included;
- a string or key holds a control, text-direction or invisible character (every
  default-ignorable one, variation selectors included) or a lone surrogate
  (`SpecUnsafeTextError`). TAB, LF and CR are allowed inside a `default`, and
  help shows them as `\t`, `\n`, `\r`;
- it is over a limit (`SpecLimitError`, with `code` and `limit`).

## Using it without host access

The core takes the spec as **text** and judges `file` and `directory` values
only through an injected `pathKind`. Import `src/core.ts` to link no file
system access into a program:

```typescript
import { Parser, SpecLoader } from "@coding-adventures/cli-builder/src/core.js";
import type { PathKindFn } from "@coding-adventures/cli-builder/src/core.js";

const pathKind: PathKindFn = (path) => myFiles.kind(path); // "file" | "directory" | "missing" | "other"
const parser = new Parser(new SpecLoader(specText), argv, { pathKind });
```

Without `pathKind`, a `file` or `directory` value is refused with
`path_check_unavailable`. A function that throws counts as `missing`.

The package root exports the same classes as `CoreParser` and `CoreSpecLoader`,
and also path-taking versions under the names they have always had: `Parser`,
`SpecLoader`, `PositionalResolver`, `coerceValue` and `validateSpec` read spec
files and look at paths with the Node adapters `readSpecFile` and
`nodePathKind`. Those two, in `src/node.host.ts`, are the only host calls in the
package. They are a hand-written bridge, to be generated from Warrant
capability contracts; `required_capabilities.json` declares them.

## Limits

Every input is bounded. The defaults are those of the
[contract](../../../specs/contracts/cli-builder/), far above the largest spec
in this repository:

| Limit (`Limits` field) | Default |
|---|---|
| `maxSpecBytes` | 262144 |
| `maxJsonDepth` / `maxCommandDepth` | 32 / 8 |
| `maxStringBytes` / `maxNameBytes` | 1024 / 64 |
| `maxCommands` / `maxFlagsPerScope` / `maxFlags` | 512 / 256 / 2048 |
| `maxArgumentsPerScope` / `maxExclusiveGroups` | 32 / 32 |
| `maxEnumValues` / `maxAliases` / `maxIdReferences` | 64 / 16 / 64 |
| `maxArgs` / `maxArgBytes` / `maxArgvBytes` | 4096 / 32768 / 1048576 |
| `maxDiagnostics` | 16 |
| `maxSuggestionBytes` / `maxSuggestionCandidates` | 66 / 1024 |

Raise one when a program needs it, for example a tool given very many files:

```typescript
new Parser("./my-tool.json", process.argv, { limits: { maxArgs: 100000 } });
```

A command line over a limit throws `ParseErrors` with one error of type
`argv_limit_exceeded`.

---

## Example Specs

The spec file (`code/specs/cli-builder-spec.md`) includes full JSON specs for:

- `echo` — variadic args, flag conflicts
- `ls` — flag stacking (`-lah`), flag requires (`-h` requires `-l`)
- `cp` — variadic sources with required trailing destination (last-wins algorithm)
- `grep` — conditional required arg, exclusive group, repeatable `-e`
- `tar` — traditional mode (`tar xvf` without dashes)
- `git` — deep subcommands, global flags, command aliases
- `docker run` — repeatable flags with values (`-p`, `-e`, `-v`)
- `java` — `single_dash_long` flags (`-classpath`, `-verbose`)

---

## Architecture

```
Parser
├── SpecLoader          loads + validates JSON, builds CliSpec
├── TokenClassifier     classifies argv tokens (DFA-based)
│   └── longest-match-first disambiguation for single_dash_long
├── ModalStateMachine   tracks parse mode (SCANNING/FLAG_VALUE/END_OF_FLAGS)
├── PositionalResolver  assigns positional tokens to arg slots (last-wins)
└── FlagValidator       checks constraints (conflicts, requires, groups)
    └── DirectedGraph.transitiveClosure for transitive requires
```

### Parsing Phases

**Phases 1 and 2 — Routing and scanning, one pass**: read each argument once.
Classify it with a `TokenClassifier` built from the flags of the scope where it
stands (global flags plus the commands named so far), and drive
`ModalStateMachine` for mode switching. A command name before the first
positional extends the scope. So an argument is a flag, a value, a command or a
positional, never two of them. A flag typed before a command that does not have
it (a root flag, say) is an `unknown_flag`. `--version` returns at once;
`--help` returns at the end, for the command the whole line names.

**Phase 3 — Validation**:
- `PositionalResolver` partitions positional tokens into argument slots
- `FlagValidator` checks all flag constraints against G_flag
- Collect all errors, throw `ParseErrors` if any

---

## Error Types

All errors include `errorType` (snake_case), `message` (human-readable),
optional `suggestion` (fuzzy match for typos), and `context` (command_path).

| Error Type | Cause |
|---|---|
| `unknown_command` | In `subcommand_first` mode, the first non-flag token is no command |
| `unknown_flag` | Flag token matches no known flag in scope |
| `missing_required_flag` | `required: true` flag absent |
| `missing_required_argument` | `required: true` argument absent |
| `conflicting_flags` | Two `conflicts_with` flags both present |
| `missing_dependency_flag` | A flag's `requires` dependency absent |
| `too_few_arguments` | Variadic arg got fewer than `variadic_min` |
| `too_many_arguments` | More positional tokens than argument slots |
| `invalid_value` | Value failed type coercion |
| `invalid_enum_value` | Value not in `enum_values` |
| `exclusive_group_violation` | Multiple flags in exclusive group present |
| `missing_exclusive_group` | Required exclusive group has no flag present |
| `duplicate_flag` | Non-repeatable flag appears more than once |
| `unexpected_value` | A boolean or count flag has an attached value (`--verbose=false`) |
| `invalid_stack` | Unknown character in stacked flags |
| `spec_error` | The JSON spec itself is invalid |
| `argv_limit_exceeded` | Too many arguments, or too many bytes |
| `path_check_unavailable` | A `file` or `directory` value, and no `pathKind` was injected |

---

## Source files

`tsconfig.json` lists every source file by name under `"files"`. There is no
`include` glob: a new file is added to the list by hand, and a removed one is
taken out. `BUILD` runs `code/scripts/check_source_list.py`, which fails on a
file in `src/` that is not listed and on a listed file that is not there.

This hand-written list is interim. When the package joins Kiln (KILN22 slice 2
onward), its Kiln change-log declarations take the list over, as Kiln's input
record, with a tombstone for each removed file.

## Development

```bash
npm ci
npm run build   # type-check
```

The tests live in
[`code/programs/typescript/cli-builder-test-cli`](../../../programs/typescript/cli-builder-test-cli);
this package's `BUILD` only builds and type-checks. See that program's `README.md`.

Warrant contract: [`code/specs/contracts/cli-builder/`](../../../specs/contracts/cli-builder/).
The package does not conform to all of it yet; its README lists what is open.
