# KILN05 — Native Kiln plan bootstrap

**Status:** Accepted implementation profile for the first native Kiln slice.
**Builds on:** KILN00 §6–§7, KILN01 §2–§5 and §6.4, KILN04 §4.9.

## Scope

`kiln plan --root DIR --package REL` parses and validates one explicit `kiln 1`
one-off BUILD target and emits deterministic JSON describing an **unresolved
structural plan**. It does not resolve tools, execute actions, compute action
keys, write a ledger, or convert repository packages. The command is an
inspection surface for native BUILD work while the existing BUILD and
BUILD_windows system remains authoritative.

The parser uses the repository's `grammar-tools`, `lexer`, and `parser` Go
modules with a source-embedded `.tokens`/`.grammar` definition and the shared
lexer `indentation` mode. Kiln must not implement a handwritten tokenizer or
parser. Bounded byte preflight, marker recognition, and validation of the
parser's AST are permitted. Input is UTF-8; CRLF and LF are equivalent, a
missing final newline is accepted, and a BOM, NUL, lone CR, or leading tab is
refused. Comments and blank lines may precede the marker.

## Accepted profile

The first nonblank, noncomment line must be exactly `kiln 1`. Exactly one
target is allowed, with a simple identifier followed by `:`. Rules, loads,
variables, interpolation, fetch, shell blocks, environment settings,
append forms, dependencies, overlays, and unknown fields are rejected with a
clear unsupported-feature diagnostic; they are never ignored and never
trigger a legacy fallback.

Allowed fields are `inputs`, `test-inputs`, `tools`, and `outputs`. A field is
a single bare path/name or parenthesized list of bare or double-quoted
strings; `()` means explicitly empty. Paths are literal, package-relative,
portable slash-separated paths. Absolute paths, `..` components, backslashes,
drive/UNC forms, and paths that escape the package are rejected. Quoted strings
are one literal value; quote characters and shell punctuation inside a quoted
value do not invoke a shell or interpolation. Indentation uses spaces, and
every indentation depth must be a multiple of the first nonzero indentation
width.

Allowed phases are `build:` and `test:`. Every target has a build phase,
including when no build block was written. The test phase is optional; when
present, it depends on that target's own build phase. Each phase contains
ordered steps, one per line. A step is either a tool invocation with literal
argv words, or one of the built-ins `copy`, `mkdir`, `remove`, and `write`.
The built-ins use literal path operands and `write` takes exactly one literal
text operand. Tool invocations must name a tool in `tools`; the planner does
not resolve or execute that name. Shell metacharacters outside quoted words
are invalid step syntax. Step order and argv order are preserved.

A package that contains a root-level `BUILD_windows` or another `BUILD_*`
platform overlay is refused. This prevents the native plan from shadowing a
legacy platform-specific recipe.

Declared output paths and built-in path operands use normalized portable
relative paths: no empty, `.` or `..` component, Windows drive syntax, or
reserved Windows device-name component. `write` requires its content operand
to be double-quoted.

When `inputs` is omitted, the planner calls `Source.Files(package, nil)` and
uses its package-relative files, including its own BUILD file and excluding
`.build/` and any nested directory containing its own `BUILD`. `inputs: ()`
means no source inputs. Explicit
patterns are expanded through `Source.Files`, are package-relative, and may
not include a nested package. The test phase receives the resolved `inputs`
plus `test-inputs`; those extra patterns appear only on test. A `test-inputs`
field without a `test` phase is rejected. `outputs` are declared literal
paths and are attached to the build phase.
Resolved paths are sorted and deduplicated; targets and phases have stable
ordering, while step and argv ordering remain source ordering.

The plan JSON labels itself as unresolved and structural. It carries no action
key, cacheability claim, resolved executable, or inferred host state. Any
validation or source error fails closed: stderr receives a diagnostic, the
command exits nonzero, and stdout contains no partial JSON.

## Acceptance checks

Tests cover deterministic output under whitespace/comment variation, LF/CRLF
and missing-final-newline equivalence, quoted argv literals, built-ins and
declared-tool checks, missing/default versus explicit-empty inputs, nested
package exclusion, invalid and unsupported constructs, path escapes including
Windows forms, and CLI failure atomicity. Tests call the pure planner with a
controlled `Source`; they do not launch host tools.

This profile is deliberately smaller than KILN01. It introduces no reusable
rules, overlays, interpolation, fetch phase, shell escape hatch, keys, or
execution semantics. Any expansion of the accepted profile requires an
explicit spec change before implementation.

## N2 execution profile (accepted; implementation pending)

This accepted amendment defines the next, separately reviewable vertical
slice. It does not change the accepted N1 plan contract above. Implementation
must wait until this specification is committed.

### Command and admission

The proposed interface is:

```text
kiln build --check --root DIR --package REL \
  [--tool NAME=SHA256@ABSFILE ...]
```

`--tool` may be omitted only when the plan declares no tools; otherwise supply
one occurrence per declared tool. `--check` is mandatory: this profile executes and verifies a disposable
build/test run but never publishes outputs to the source tree, `.build/`, or a
ledger. The command calls the N1 planner directly and consumes its in-memory
`NativePlan`; it does not accept plan JSON or reparse a caller-supplied plan.
Exactly one package and one target are admitted. Rules, overlays, fetch,
interpolation, shell, environment declarations, multiple targets, and every
other N1-refused construct remain refused. A `test` phase with at least one
step is mandatory for execution. N1's mandatory but possibly empty `build`
phase remains valid; the acceptance fixture has a nonempty build phase.

Each `--tool` value binds one exact N1-declared tool name to a caller-supplied
SHA-256 and absolute file path. A N2 tool name must be an N1 logical
identifier matching `[A-Za-z_][A-Za-z0-9_-]*`; N1 `//...` names are refused
for execution. Pins form a bijection with declared tools: missing, duplicate,
extra, or malformed pins fail before execution. The hash is lowercase
64-digit SHA-256. Open the absolute pin path from a held filesystem-root
handle, walking components without following links. Pin the leaf with
`O_PATH|O_NOFOLLOW|O_CLOEXEC`, then `fstat` that held inode and require a regular
file before any readable open. Acquire a readable handle only to that exact
held regular inode as specified below. Copy through that verified handle into
private staging and hash
the staged bytes. The staged filename is the logical tool name.
The action's only `PATH` directory contains these immutable staged files, so
the sandbox's `PathLookup` resolves the logical `argv[0]` while preserving the
plan's original argv. No host `PATH` is consulted. Reject NUL in tool
operands and every argument before a phase starts. After N1 literal decoding,
all arguments and builtin `write` text must remain valid UTF-8 as well as
NUL-free; an escape that decodes to invalid UTF-8 is refused. A pin digest is
an integrity check, not an action key or cache entry.

Execution limits are 32 caller-pinned tools, 64 MiB per executable, 256 MiB
total staged executable bytes, and 256 total phase steps. The running Kiln
executable counts toward both executable-byte limits, including when there
are no tool pins. The 32-tool limit counts caller pins only; it does not count
Kiln. Tool names are at most 64 bytes and target identifiers at most 256
bytes. Tool and runner staging is private and uncached.

The initial execution profile is Linux/amd64 only. Planning remains available
on other hosts, but `kiln build --check` must explicitly refuse there before
argument parsing, input admission, or resolving/running tools, using the existing
`SANDBOX` diagnostic and exit status 1 with no stdout. The guard uses the actual
runtime GOOS/GOARCH and admits only the exact `linux`/`amd64` pair. Android is
not admitted merely because Go's Android target satisfies a `linux` build tag.
Planning remains platform-independent. Caller-pinned tools and the Kiln executable used
by the native supervisor are single-file static Linux/amd64 executables with
no dynamic interpreter or shared-library dependency. Before sandbox execution,
Kiln obtains a trusted handle to the executable image that is actually
running, copies its bytes into an exclusively created private control-staging
file, closes all writable handles, and verifies the staged digest against the
source stream. It applies the static Linux/amd64 ELF profile check to the
staged bytes. Do not require `O_NOFOLLOW` on `/proc/self/exe`: it is a kernel
magic link, not an ordinary symlink-safe file path. Launch the native
supervisor from this exact protected staged copy, and set `Config.KilnExe` to
its canonical private path, so `CheckHost` verifies the same image that is
running. The runner is kept outside every action-visible root and `PATH`.
The native supervisor re-executes the running image as sandbox init, so
checking only caller-pinned tools is insufficient. Reject unsupported runner
or tool profiles before sandbox execution; never bind host `/lib`, `/usr`, an SDK, or a
dynamic loader to rescue a dynamic binary. Integration-test Kiln/test binaries
used on the capable runner must also be built with `CGO_ENABLED=0` for this
same reason. There is no ambient host `PATH`, SDK, compiler, or library root:
the action's `PATH` names only the private read-only directory of verified
tools, and sandbox read-only roots contain only that tool staging directory.
Kiln does not invoke or interpret a shell; a caller-pinned program may itself
implement one, but remains confined by the same sandbox. Each planned argv
vector is passed directly.

For N2, both the runner and each caller tool must be a little-endian ELF64
`ET_EXEC` for `EM_X86_64`, with the System V or Linux ABI. Use the ELF header
and its ordinary, bounded program-header table to validate the staged bytes.
Reject `PT_INTERP`, `PT_DYNAMIC`, extended program-header numbering and
malformed load ranges. The entry address must fall within the file-backed bytes
of an executable `PT_LOAD`. Static PIE (`ET_DYN`) is outside this fixture
profile. Optional section headers are irrelevant to admission.

### Device-safe parent admission

For checkout/control reads and mutable caller-tool paths, O_NONBLOCK on a
readable open is insufficient type admission: opening a device can invoke its
driver before fstat. First pin the leaf with O_PATH/no-follow/atomic CLOEXEC,
check regular type, existing expected identity/snapshot and byte limits, then
keep that pin live while obtaining the exact readable inode. The parent may use
the decimal owned pin descriptor beneath a held trusted kernel current-process
`/proc/self/fd` directory. Verify procfs filesystem type; host control of current-
process procfs is a separate explicit platform prerequisite, not implied solely
by that type check. Follow only this internally constructed descriptor magic
link, never a caller-provided procfs/link path. Open the readable handle with
O_RDONLY/nonblocking/atomic CLOEXEC and revalidate against the FIRST pin snapshot.
No path-based fallback or new sandbox-visible host root is allowed. Close every
owned partial handle on error. The verified readable handle retains the inode
once acquisition completes; preserve the existing bounded-read and after-read
snapshot checks. The trusted `/proc/self/exe` runner-handle exception is unchanged.

Apply this to `.kilnignore` as well as BUILD and selected inputs. Only ENOENT
from the initial control-file leaf lookup means `.kilnignore` is absent. After
that leaf is pinned, stat/procfs/readable-reopen failures refuse admission; they
must not become default-ignore fallback. Control-file revalidation needs only
an O_PATH pin and metadata comparison, not a readable open. Retain all existing
N1 ignore, regular-file listing, nested-boundary and selector semantics. These
changes do not alter private phase workspaces, native lifecycle or legacy traced
execution. An accessible special inode in the supplied filesystem is required
for the device-open hazard; a Git commit alone cannot supply such an inode.

### Frozen inputs and phase workspaces

Kiln takes one consistent package inventory and reads the package `BUILD`
once beneath a held package-root handle. Pin it with O_PATH/no-follow/atomic
CLOEXEC, `fstat` the pin and require a regular file before a readable open.
Compare that first snapshot with the `BUILD` entry in
that same inventory, whether or not `BUILD` is selected as an input. Freeze
those exact bytes and use that byte slice for the N1 parser/planner. Resolve
all N1 input patterns from that same inventory; do not plan from one BUILD or
file listing and freeze from a later one. Preserve N1 regular-file/symlink
inventory, matching and unmatched-selector semantics, platform-overlay
checks, and nested-`BUILD` package boundaries. Special files are additional
execution-admission refusals only: they must not be added to the N1 inventory,
planner results, overlay discovery, or nested-package discovery. A special
entry may be checked against the same selectors solely to refuse execution
when it would be a selected input under those selectors. In particular, a
FIFO at a nested `BUILD` path must not hide regular files or change the N1
nested-package boundary result. `Source.Folder.Files` currently omits special
files, and the ordinary source opener checks a leaf with `Lstat` before
opening it, leaving a type-change race. Open each resolved input beneath the
held package root by walking components without following links. Pin the leaf
with O_PATH/no-follow/atomic CLOEXEC, require a regular file and compare its first
identity/type/metadata with the matching N1 inventory entry before acquiring a
readable handle to that exact held inode. A regular
file replaced by a FIFO or link between inventory and open is refused without
blocking. If `BUILD` is a declared input, reuse its frozen copy; never reopen
it for execution. A resolved file that disappears or changes identity while
read is an error. Traversal, links in any component, non-regular files,
FIFOs, handle-identity changes, and invalid UTF-8/control path bytes fail
closed. Native execution inventory also has metadata admission limits,
independent of selected-input limits: at most 1,048,576 encountered entries,
128 MiB cumulative full-relative-path bytes, and 128 components per relative
path. Enumerate directory names in batches of at most 128. Charge each raw
encountered entry and its prospective full relative path before joining or
storing the path, applying ignore filters, or descending into it. Exceeding
any metadata limit refuses the native input admission without returning a
partial inventory or entering a tool. Existing `.git` and ignored-directory
pruning semantics remain unchanged; entries encountered before pruning count
toward the limits. Admitted inventories preserve N1 file listing, ordering,
matching, and boundary behavior. The 128 MiB path budget bounds the total
relative-path metadata retained or considered during one inventory; it does
not change the 4,096 distinct selected input file, 16 MiB per file, or 256 MiB
total frozen input byte limits.

Before those selected-file limits apply, nested-package exclusion must also
have bounded work: test each regular or special candidate and its
slash-delimited ancestors against the nested BUILD-directory map. The number
of boundary lookups depends only on that candidate's path depth, independently
of the number of sibling nested packages. Do not scan all nested boundaries
per candidate. Preserve N1's exact equality/component-prefix exclusions,
near-prefix distinction, sorting, ignore and unmatched-selector behavior; this
lookup must not introduce path normalization or a new source policy.

Build and test use distinct, fresh workspaces outside the checkout. Each
workspace contains only the target package's inputs for that phase, copied as
regular files; it has no `.git`, sibling package, parent configuration,
unlisted checkout file, or hard link to source. Build steps run serially in
their workspace. Test steps run serially in a second workspace that is
populated from the frozen original `inputs` and `test-inputs`, plus copies of
the declared build outputs that passed collection checks. The test workspace
never receives the build workspace itself or its unlisted scratch files.
Build inputs are N1 `inputs`; test inputs are N1 `inputs` plus `test-inputs`.
Shared build/test inputs are legal and stored once. N1 canonicalizes repeated
output declarations to one path. Reject exact input/output collisions and
any file-path ancestor/descendant collision in the union of input and output
paths before execution. There are at most 256 distinct declared outputs; each
is at most 16 MiB, aggregate output is at most 64 MiB, and each output path is
at most 256 UTF-8 bytes. The package argument is at most 4,096 UTF-8 bytes.

After the build phase, every declared output must exist beneath the build
workspace as a regular file. Traversal, intermediate or final symlinks,
FIFOs, sockets, devices, missing outputs, duplicate/colliding paths, and
per-file or aggregate output-limit violations fail closed. Kiln reads each
output through rooted no-follow/nonblocking handles with identity checks,
hashes the bytes being transferred, and copies those bytes into the fresh
test workspace. These digests protect the build-to-test handoff only; they are
not cache keys. No build output is copied to the checkout.

The `copy`, `mkdir`, `remove`, and `write` steps remain confined to the active
phase workspace. Their semantics are narrow: `copy SRC DST` copies one
regular file to a nonexistent destination; `mkdir DIR` creates one new
directory; `remove PATH` removes one regular file or empty directory; and
`write PATH TEXT` creates a new regular file with the exact UTF-8 bytes of the
literal text. Parent directories must already exist. Existing destinations,
missing paths, links, special files, and traversal fail. Builtins never
follow links, recurse, overwrite, or invoke host `RemoveAll`. Operands are
package-relative paths resolved beneath the held workspace root. Step argv
and order remain exactly those in the N1 plan.

### Sandbox and lifecycle

Each tool step uses an N2-only supervisor to launch the existing Linux/amd64
sandbox init and apply its configuration, mount, privilege, and seccomp
checks. Legacy `sandbox.RunExec` retains its traced spawn and wait sequence.
The package-content directory itself is `Config.RepoRoot`; `exec.Cmd.Dir` is
its absolute host path, and the sandbox cwd and action are both `.`. The
command holds and identity-checks its directory handle, which is
also the anchor for host builtin and output access. A tool that replaces the
phase root causes refusal. A fresh private `HOME` and `TMPDIR` are used for
each step; step state within a phase is the phase workspace only.
The SHA-256 of the exact sealed sandbox configuration is passed to the helper
and checked before execution. `StateRoots` and `Masks` are empty. The
environment is constructed from an empty base with only `PATH`, `HOME`,
`TMPDIR`, fixed locale, and `SOURCE_DATE_EPOCH`; credentials, inherited
environment, and unrelated file descriptors are absent.

The tool/control staging base is a unique per-invocation directory under a
trusted private user data path, created with owner-only `0700` permissions.
It is disposable staging, not a persistent cache. Check every existing path
component without following links; refuse if the location is under the
checkout, phase workspaces, sandbox `TMPDIR`, `/tmp`, `/var/tmp`, or `/run`.
The RepoRoot, private HOME/TMPDIR, sealed config/control files, and verified
tool directory are distinct and nonoverlapping. Verified tools are the sole
`RoRoots` entry, mounted read-only; control files are not reachable in steps.
The layout must pass `Config.Validate` and `Config.CheckHost` without adding
broad host roots or weakening KILN04. Refuse if no suitable base exists.

KILN04's Linux network namespace has private loopback. N2 promises that a
step cannot reach host services or external networks; it does not promise
that no socket call can succeed on sandbox-local loopback. No fetch step or
host network is permitted.

Phases and steps are serial. Before any tool can enter, the native supervisor
must atomically acquire a stable kernel handle for that exact namespace init
(prefer a pidfd obtained atomically at spawn), or keep init behind a private,
fail-closed initialization gate until it owns the verified handle and can
service cancellation. If handle acquisition fails or cancellation is already
pending, prevent tool entry. The dedicated native supervisor owns the
cancellation reader, init handle, and completion writer; the tool inherits
none of them. Before another step begins, before output inspection, and before
cleanup, the supervisor must positively confirm the step and all
PID-namespace descendants exited and were reaped. For every completed spawn,
including normal and failed tool exits, it sends a private per-step
acknowledgement only after a terminal `Wait4` result for that exact child and
confirmed descendant reaping. On handled cancellation, deadline, SIGINT, or
SIGTERM, it sends `SIGKILL` to that exact init through the stable handle,
waits for its terminal result and descendant reaping, then acknowledges
quiescence. A handled cancellation stops later steps even if the child
concurrently succeeds. A missing or failed acknowledgement produces no
receipt, preserves residue, and reports the run ID; wrapper exit or channel
EOF is not quiescence. The sandboxed step cannot write the acknowledgement
channel. An
outer process-group kill is insufficient because descendants may call
`setsid`; this adds no trace syscalls to the legacy route. Refuse execution if
the required stable-handle, wait, or acknowledgement behavior is unavailable.
The fixed five-minute deadline starts cancellation; it does not guarantee a
hard bound on an uninterruptible kernel wait. No cleanup guarantee is made
after uncatchable SIGKILL or host loss.

Wrapper exit, channel EOF, or lost supervisor without a valid completion
acknowledgement is not proof of quiescence. Cleanup is allowed only after
confirmed quiescence. A cleanup error is a run
failure with no receipt. If quiescence is unknown, do not recursively delete
owned state; preserve it and report a generated run identifier for locating it
under the configured private base. Before the initial run-directory handle and
identity are established, any open, ownership-check, or identity failure also
preserves the candidate name without unlinking it; diagnostics use the fixed
`CLEANUP` code and generated run identifier. Pin and identify the trusted runs
parent before `mkdir` so a parent-handle failure cannot create an untracked
candidate. Any handled signal or phase/output/cleanup
failure stops later steps. Child stdout/stderr are drained and discarded, so
tool output is never copied into diagnostics. Stderr uses exactly one UTF-8
line, `kiln: CODE [phase=PHASE step=N] [run=ID]\n`, omitting inapplicable
optional fields. Codes are from the fixed set `USAGE`, `ADMISSION`, `INPUT`,
`TOOL_PIN`, `SANDBOX`, `STEP`, `OUTPUT`, `TIMEOUT`, `CANCELLED`, `CLEANUP`,
`RESIDUE`, and `INTERNAL`; step numbers are one-based and run IDs are 16
lowercase hex digits. The line is at most 256 bytes including LF, contains no
other control characters, raw host paths, or tool output, and is therefore
bounded below the 4,096-byte stderr ceiling. If formatting fails, Kiln emits
`kiln: INTERNAL\n`.

### Receipt, limits, and acceptance

On complete success, stdout contains one compact JSON line after test success
and cleanup. The exact v1 key order and types are `schema` (string, value
`kiln.native-run.v1`), `package` (relative path string), `target` (string),
`build_steps` (integer), `test_steps` (integer), `tools` (array of objects
with `name` string then `sha256` lowercase hex string, sorted by name), and
`outputs` (array of objects with `path` string, `size` integer, then `sha256`
lowercase hex string, sorted by path). JSON has no insignificant whitespace
and ends with one LF. It contains no host path, environment, or resolution
state. Receipt size is at most 256 KiB; a conservative worst-case encoding is
computed from bounded fields before execution and refused if it could exceed
the limit. Internal errors go to stderr, identify phase/step where applicable,
contain no raw host path or tool output, and produce no receipt bytes before
publication. The receipt is a run report, not a cache key or proof of
reproducibility.

Exit status is 0 for success, 2 for CLI syntax/usage errors, 1 for plan or
admission refusal, step failure, timeout, or cleanup failure, 130 for handled
SIGINT, and 143 for handled SIGTERM. A handled signal status takes precedence
over the child status; if the parent itself is killed before handling it,
there is no promised status or cleanup. All prepublication failures produce
no receipt bytes.

Encode and hold the complete receipt privately. After successful test and
cleanup, serialize the final publication decision with handled cancellation
and deadline. A cancellation or deadline accepted before that decision emits
no receipt bytes and retains its specified status. Committing publication
authorizes one write of the buffered line. Later cancellation does not relabel
successful delivery. Success requires the writer to accept every byte without
error. The native publisher handles `SIGPIPE` only around this write so a
closed stdout pipe becomes a failed write without entering cancellation
handling. On a short or failed write, do not retry or publish another receipt;
report `kiln: INTERNAL` followed by LF on stderr and exit 1 if reporting remains
possible. A transport failure or process loss during publication can expose
any prefix, including the full line; Kiln cannot retract it or guarantee
delivery. All prepublication failures keep stdout empty. Callers must require
exit 0 and a complete valid receipt line.

The N2 acceptance slice is one private, uncached invocation of
`kiln build --check` on Linux/amd64, with one native target and serial build
followed by a mandatory nonempty test in fresh phase directories. Its fixture
uses a small static Go executable compiled once with `CGO_ENABLED=0`; the test
caller supplies its exact SHA-256 pin. The fixture must execute a real build
step that creates a declared output, then a nonempty test step that consumes
and checks those exact bytes. On a capable Linux/amd64 sandbox runner it must
run, not skip. Acceptance preserves all N1 plan tests and covers:

- exact build/test ordering, literal argv (wildcards and shell punctuation
  remain literal), and all four confined builtins;
- source/test separation, output handoff byte/digest equality, and refusal to
  transfer unlisted build scratch;
- phase mutation never changing frozen inputs or the checkout;
- missing, extra, duplicate, malformed, wrong-digest, linked, non-regular,
  dynamically linked, or wrong-architecture tool pins and a dynamic or
  unsupported or over-limit Kiln self executable, original executable-path
  replacement, and control-file invisibility;
- missing, linked, traversing, non-regular, colliding, and over-limit inputs
  and outputs, plus FIFO and intermediate-link attacks, including refusal
  without hanging when a resolved regular input becomes a FIFO or link;
- undeclared tools, absent or empty test phase, tool/build/test failure,
  cancellation before tool entry, cancellation with a `setsid` grandchild,
  descendant reaping, supervisor loss without acknowledgement, cleanup
  failure, and absence of host credentials or external network access.

Success receipts are compared byte-for-byte across repeated runs. Every
negative case checks nonzero status, no success receipt, phase/step diagnostics
where applicable, no source-tree changes, and no later step. Once quiescence
is confirmed, tests require no surviving process and no owned workspace after
successful cleanup. For cleanup failure or unknown quiescence, tests instead
require that owned residue is preserved, reported by run identifier, and not
removed while a descendant might still be alive. This profile imposes no
aggregate quota on writable phase scratch: the byte limits cover frozen
inputs, pinned tools, declared outputs, and the receipt, not arbitrary
temporary files written by a tool. This slice establishes native execution
only; it adds no scheduler, cache, ledger, rules, or CI selection work and
makes no speed claim. N2x owns the SDK/tool closure needed for a real Go package
build on every supported OS, including Linux, and the native isolation needed
on macOS and Windows. Complete N2x before migrating a real Go package; this
fixture does not prove that SDK closure. Measure a real package migration
separately before claiming CI savings.
