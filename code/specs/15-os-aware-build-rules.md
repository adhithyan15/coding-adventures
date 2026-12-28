# OS-Aware Starlark BUILD Rules

## Status

Target behavior; **not yet implemented** by the build tools. The Go reference
(the tool CI runs) evaluates Starlark `BUILD` files but ignores a target's
`commands` and hardcodes commands per rule; `_ctx` is not injected. The ports
disagree with each other. Issue
[#24106](https://github.com/adhithyan15/coding-adventures/issues/24106) tracks
the work in slices:

| Slice | Content | State |
|-------|---------|-------|
| 1 | This amendment; the `ts_binary` rule; the Go quoting package `internal/cmdrender` (not yet called by the build tool); conformance cases | done |
| 2 | Go Starlark interpreter defects: comprehensions, `list.append`, `format`, `dict.get`, unsupported constructs ([#24128](https://github.com/adhithyan15/coding-adventures/issues/24128)) | remaining; blocks slice 3 |
| 3 | Go wiring: inject `_ctx`, render `commands` through `cmdrender`, make the errors below fatal | remaining |
| 4 | Ports: Python, then TypeScript, Rust, Elixir, Perl and Swift; check Ruby and C# for parity | remaining |

Slice 3 must also handle these:

- A rendered POSIX line starts with `'`. Code that rewrites BUILD lines or
  inspects them by their first word, including the executor's script scanning in
  `script_locks.go`, must recognise the quoted form.
- `cmd.exe` searches the current directory before `PATH`, so a bare `program`
  can be satisfied by a file in the package directory.

Conformance is defined by
[`build-tool-conformance.md`](build-tool-conformance.md).

## Specification

### Problem

The monorepo has **79 BUILD_windows files** that exist as stopgaps because:

1. `GenerateCommands()` in the build tool hardcodes Unix shell syntax (e.g., `".[dev]"` quoting, `2>/dev/null` redirects).
2. Shell BUILD files contain platform-specific commands.
3. BUILD file authors must create per-platform variants manually.

This doesn't scale. Adding a new OS means adding more BUILD variants to every package.

### Solution

Make Starlark BUILD rules inherently OS-aware:

1. The build tool **injects a `_ctx` dict** into every Starlark scope via a proper VM-level global injection mechanism.
2. A `cmd.star` library provides `cmd()`, `cmd_windows()`, `cmd_linux()`, `cmd_macos()`, `cmd_unix()` functions that read `_ctx["os"]`.
3. Rules compose platform-specific and universal commands. Platform-irrelevant commands return `None` and are filtered out.
4. The build tool reads the final `commands` list from `_targets` and renders each structured command to a shell string. That list is **authoritative**: it, and nothing else about the target, decides what runs.

BUILD file authors write a single Starlark BUILD file. No BUILD_windows, no BUILD_mac, no BUILD_linux.

### Non-goals

- Changing how shell BUILD files work (full backward compatibility).
- Adding OS detection to the Starlark VM itself (the VM is language-agnostic).
- Rewriting the executor's shell dispatch. The current `cmd /C` Windows path is
  a known gap governed by `B05-build-windows-executor.md`; it is not accepted as
  portable behavior.

---

## `_ctx` Build Context Schema (v1)

The build tool constructs this dict and injects it as a global variable named `_ctx` into every Starlark execution scope.

### Schema

```starlark
_ctx = {
    # --- Version ---
    "version":   1,          # Schema version (integer, incrementing)

    # --- Platform ---
    "os":        "darwin",   # "darwin", "linux", "windows", "freebsd", "openbsd", ...
    "arch":      "arm64",    # "amd64", "arm64", "386", "riscv64", ...
    "cpu_count": 10,         # Number of logical CPUs

    # --- Environment ---
    "ci":        False,      # True when running in CI (GitHub Actions, etc.)

    # --- Paths ---
    "repo_root": "/path/to/repo",  # Absolute path to repository root
}
```

### Field Reference

| Field | Type | Source (Go) | Description |
|-------|------|-------------|-------------|
| `version` | int | `1` (constant) | Schema version for backward compatibility |
| `os` | string | `runtime.GOOS` | Operating system identifier |
| `arch` | string | `runtime.GOARCH` | CPU architecture identifier |
| `cpu_count` | int | `runtime.NumCPU()` | Logical CPU count for parallelism decisions |
| `ci` | bool | `os.Getenv("CI") != ""` | Whether running in a CI environment |
| `repo_root` | string | CLI `-root` flag | Absolute path to the monorepo root |

### OS Identifiers

All build tools normalize their platform detection to Go's `runtime.GOOS` values:

| Value | Platform | Go | Python | TypeScript | Rust |
|-------|----------|-----|--------|-----------|------|
| `"darwin"` | macOS | `runtime.GOOS` | `platform.system()=="Darwin"` | `os.platform()=="darwin"` | `consts::OS=="macos"` |
| `"linux"` | Linux | `runtime.GOOS` | `platform.system()=="Linux"` | `os.platform()=="linux"` | `consts::OS=="linux"` |
| `"windows"` | Windows | `runtime.GOOS` | `platform.system()=="Windows"` | `os.platform()=="win32"` | `consts::OS=="windows"` |

### Versioning Rules

- **`version`** is required. Consumers SHOULD check it if they depend on specific fields.
- **Additive changes** (new fields) do NOT require a version bump.
- **Breaking changes** (removing, renaming, or changing field semantics) require `version` → v2.
- The build tool always sets `version` to its current constant.

| Change | Version Bump? | Reason |
|--------|---------------|--------|
| Add `"user"` field | No | Additive |
| Add `"go_version"` | No | Additive |
| Rename `"os"` → `"platform"` | Yes → v2 | Breaking |
| Remove `"repo_root"` | Yes → v2 | Breaking |
| Change `"cpu_count"` int → string | Yes → v2 | Breaking |

---

## Injection Mechanism: VM-Level Global State

### Layer 1: GenericVM

Add `InjectGlobals(globals map[string]interface{})` to the GenericVM. This pre-seeds named variables into the VM's global scope before execution begins.

- Injected globals are merged into `Variables` (they don't replace the map).
- If a key already exists, the injected value overwrites it.
- This is a general-purpose mechanism — not specific to `_ctx`.

### Layer 2: Starlark Interpreter

Add `WithGlobals(globals map[string]interface{})` as an `InterpreterOption`. The interpreter calls `vm.InjectGlobals(interp.Globals)` after creating each VM instance — including VMs created for `load()` calls. This means `_ctx` is automatically available in every loaded `.star` file.

### Layer 3: Build Tool

The build tool constructs the `_ctx` dict from runtime information and passes it via `WithGlobals({"_ctx": ctxDict})` when creating the interpreter.

---

## Structured Commands

### `cmd()` Function

The `cmd()` function (in `cmd.star`) creates a structured command dict:

```starlark
def cmd(program, args=[]):
    return {"type": "cmd", "program": program, "args": args}
```

### Platform-Specific Variants

Each variant checks `_ctx["os"]` and returns `None` if the current OS doesn't match:

```starlark
def cmd_windows(program, args=[]):
    if _ctx["os"] != "windows":
        return None
    return cmd(program, args)

def cmd_linux(program, args=[]):
    if _ctx["os"] != "linux":
        return None
    return cmd(program, args)

def cmd_macos(program, args=[]):
    if _ctx["os"] != "darwin":
        return None
    return cmd(program, args)

def cmd_unix(program, args=[]):
    if _ctx["os"] == "windows":
        return None
    return cmd(program, args)
```

Adding new platforms (e.g., `cmd_freebsd()`) requires only a new function in `cmd.star`. No build tool changes.

### `filter_commands()`

Removes `None` entries from a command list:

```starlark
def filter_commands(cmds):
    result = []
    for c in cmds:
        if c != None:
            result.append(c)
    return result
```

### Command Selection

For each target in `_targets`:

| Target dict | Result |
|-------------|--------|
| has no `commands` key | legacy per-language generator (the only fallback) |
| `commands` is a list that keeps at least one command after `None` entries are removed, all of them valid | those commands, rendered, in order |
| `commands` is not a list (including `None`) | fatal build error |
| the list is empty, or holds only `None` | fatal build error |
| any other entry is not a valid command | fatal build error |

A **valid command** is a dict with exactly the keys `type`, `program` and
`args`, where `type` is the string `"cmd"`, `program` is a string whose
**entire** text matches `[A-Za-z0-9._+-]+`, and `args` is a list whose every
item is a string. Nothing is converted: an integer argument is an error, not
its decimal text.

Test `program` with a full match (`fullmatch`, or anchors `\A` and `\z`), never
with `^...$`. In Python and Perl `$` also matches before a final newline, and in
Ruby `^` and `$` are line anchors, so `"npm\n"` or `"npm\n& calc"` would pass.
The `cmd.exe` renderer emits `program` bare, so that would run a second command.
An invalid command is reported as `STARLARK_COMMAND_INVALID`.

A parse, load or evaluation error is also fatal. After a file has been
identified as Starlark, a build tool MUST NOT run its raw lines as shell, skip
the package, or use the legacy generator because evaluation failed. A rule with
nothing to do on some platform must still emit a command; an empty list is never
a successful build.

### `deps` installs nothing

`deps` is **metadata only**. It informs dependency resolution and change
detection. No rendered or generated command is derived from it, and it installs
nothing. A rule that needs dependencies installed must say so in `commands`.
In particular, transitive `file:` installs for TypeScript are not provided by
`deps`; that is
[#24104](https://github.com/adhithyan15/coding-adventures/issues/24104).

### Command Rendering

The executor runs each rendered line through a shell (`sh -c <line>`, or
`cmd /C <line>` on Windows), so rendering MUST make every argument inert: the
program receives exactly the strings in `args`, and the shell performs no
command substitution (`$(...)`, backticks), variable expansion, globbing, word
splitting, or command separation or redirection (`;`, `&`, `|`, `<`, `>`,
newline). The renderer is chosen by the target shell. It takes the operating
system as an explicit parameter; it does not read it from the host. A renderer
MUST reject a shell it does not know or support; it never picks a default.

For both shells the renderer first applies the validity rules above, and it
rejects any argument that contains a NUL byte or is not valid UTF-8. Every
rejection is a fatal build error that names the command and argument index.

#### POSIX `sh` (every OS except `windows`)

1. For `program` and then each argument, emit `'`, then the string with each
   `'` replaced by the four characters `'\''`, then `'`.
2. Join the results with one ASCII space.

Every token is quoted, always; there is no "safe" unquoted form. An empty
argument is `''`. Inside single quotes `sh` gives no byte a special meaning, so
newlines, carriage returns and all metacharacters are literal. Quoting
`program` also stops it being read as a reserved word or alias.

```text
program echo, args ["a b", "$(id)", "it's"]
'echo' 'a b' '$(id)' 'it'\''s'
```

#### Windows `cmd.exe`

`cmd.exe` cannot be given every byte inertly: it expands `%NAME%` even inside
double quotes (and `!NAME!` when delayed expansion is enabled), a line break
ends the command, and it does not understand the C runtime's `\"` escape, so an
embedded quote flips its quoting state and exposes what follows. The renderer
therefore **rejects instead of escaping**:

1. Reject any argument containing `"`, `%`, `!`, or a control character
   (U+0000 to U+001F, or U+007F) other than tab.
2. Emit `program` bare. The validity pattern already excludes every
   metacharacter, and a line that does not begin with `"` is not subject to
   `cmd /C`'s removal of the first and last quote.
3. For each argument, count its trailing backslashes, then emit `"`, the
   argument, that many additional backslashes, and `"`. Without the doubling,
   the C runtime would read a final `\` plus `"` as a literal quote.
4. Join with one ASCII space.

Inside double quotes `& | < > ^ ( )` and spaces are literal to `cmd.exe`.

The line MUST reach `cmd.exe` verbatim. Re-escaping it as an argv element (for
example when an exec wrapper is launched with standard C runtime quoting)
breaks the guarantee; slice 3 must cover that path.

If the Windows executor moves to PowerShell (see
[`B05-build-windows-executor.md`](B05-build-windows-executor.md)), these rules
do not carry over. A PowerShell algorithm MUST be specified here before that
change.

#### What quoting does not cover

Quoting protects the shell that launches `program`. It cannot control how the
program reads its own arguments: `sh -c`, `eval`, `cmd /C`, an option parser, or
a Windows program whose ANSI code page maps a look-alike character to `"`.
Windows batch files (the "BatBadBut" class) are outside the guarantee when they
re-read their arguments as command text, for example by re-expanding `%~1` or by
re-wrapping them with `set "X=%*"`. Choosing such a program is a decision of the
rule author, and values from outside the rule must not be passed to it
as code.

The conformance field `rendered_commands` is a separate, process-free
**display** form. It is never passed to a shell.

---

## Rule Updates

Each rule file adds a `"commands"` field to `_targets`:

```starlark
load("code/packages/starlark/builtins/cmd.star", "cmd", "filter_commands")

_targets = []

def py_library(name, srcs=[], deps=[], test_runner="pytest"):
    cmds = [cmd("uv", ["pip", "install", "--system", "-e", ".[dev]"])]
    if test_runner == "pytest":
        cmds.append(cmd("python", ["-m", "pytest", "--cov", "--cov-report=term-missing"]))
    else:
        cmds.append(cmd("python", ["-m", "unittest", "discover", "tests/"]))
    _targets.append({
        "rule": "py_library",
        "name": name,
        "srcs": srcs,
        "deps": deps,
        "test_runner": test_runner,
        "commands": filter_commands(cmds),
    })
```

### Backward Compatibility

- Targets WITH a `commands` key → build tool uses the command renderer, and an
  unusable value is fatal (see [Command Selection](#command-selection)).
- Targets WITHOUT a `commands` key → build tool falls back to
  `GenerateCommands()`.
- Shell BUILD files → completely unchanged.

---

## Migration Path

1. **Pilot**: Convert 3 packages (1 Python, 1 Rust, 1 Elixir) to Starlark BUILD files.
2. **Batch**: Convert remaining ~76 packages in groups by language.
3. **Delete**: Remove all BUILD_windows files.

After migration, a package that previously needed two files (BUILD + BUILD_windows) has one Starlark BUILD file that works everywhere.

Until that migration is complete, platform-specific shell overrides take
precedence over Starlark according to the conformance contract. Structured
command support must not cause an existing `BUILD_windows`, `BUILD_mac`, or
`BUILD_linux` escape hatch to be ignored.
