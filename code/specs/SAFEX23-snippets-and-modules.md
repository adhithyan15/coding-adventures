# SAFEX23: snippets, composition and modules

## 0. Status and scope

**Status: partly implemented.** This was written before implementation.
`rust/safex-lang` now implements §2–§7, §9 and §10. SafeX ships no file-system
module loader (§7.3). §8 is not implemented.
§12 gives the evidence for each claim, and §12.2 the choices made where this
text was silent. It extends:
- [SAFEX20](SAFEX20-readable-pattern-language.md), the readable SafeX
  language;
- [SAFEX21](SAFEX21-pattern-vm.md), the pattern IR and VM.

It relaxes nothing in [SAFEX00](SAFEX00-checked-pattern-language.md). Every
guarantee here is a **design requirement**, not an established fact. §12 gives
the evidence status of each one, in the same form as SAFEX21 §12.

**The goal.** People should build patterns from named pieces that someone
wrote, tested and documented once, the way programs are built from functions.
Nobody should have to copy a date pattern into an address pattern by hand.
You write `date`, and the compiler does the rest.

This spec defines three things:
1. **Snippets:** named, reusable pattern fragments.
2. **Composition:** how a snippet is used inside another snippet or pattern,
   including snippets that take other snippets as arguments.
3. **Modules and imports:** how snippets are shared between files and
   packages, and how the standard library, SAFEX22 (standard built-ins), is delivered.

## 1. Commitments

These are design requirements:
- **SFX-C1: composition never weakens a check.** A composed pattern is
  checked as a whole, under every check SAFEX20 and SAFEX21 define, including
  ambiguity, budgets, placement and the primitive preconditions. A snippet
  that passed its own checks is never assumed to be fine inside another,
  because new problems appear at the seams (§5).
- **SFX-C2: composition adds no power.** A composed pattern means exactly
  what the same pattern written out by hand means (§3), so it has the same
  class and the same SAFEX21 cost model. Composition adds no recursion
  (§6.1).
- **SFX-C3: names are explicit.** Every name a file uses is either declared
  in that file or imported by name. Only the built-in vocabulary of SAFEX20
  §4 is implicitly available.
- **SFX-C4: loading is a capability.** The core never touches a file system
  or network itself. The host supplies modules through an injected loader
  with the narrowest authority possible (§7.3).

## 2. Snippets

```ebnf
file          = [ version_line ] , { import | parameter_decl
                                     | snippet_decl | pattern_decl } ;
snippet_decl  = [ "private" ] , "snippet" , name , [ formals ] , ":" ,
                NEWLINE , INDENT , steps , DEDENT ;
formals       = "(" , name , { "," , name } , ")" ;
```

Names follow SAFEX20 §3: `[a-z][a-z0-9_]*`. A name can never be a keyword.
Readable multi-word names use underscores, such as `clock_time`.

A **snippet** is a named sequence of steps **without a scope line**. It is a
fragment, not a runnable pattern: it says *what* the text looks like, not
*where* it must appear. A **pattern** (SAFEX20 §4.1) is the only runnable
unit, because only a pattern has a scope.

```text
snippet clock_time:
    capture hour: exactly 2 digits
    ":"
    capture minute: exactly 2 digits
```

A pattern cannot be used inside another pattern, because its scope would
contradict the scope of the pattern using it. To share a pattern's body,
declare it as a snippet and use that snippet in each pattern.

Snippets in a file are public unless marked `private`. A private snippet can
be used only in its own file.

## 3. Using a snippet

A snippet's name is a step, so it can go anywhere a step can: in a sequence,
in a choice, under a repetition, or as the thing a capture captures.

```text
use date from "std/datetime"

pattern meeting_slot:
    whole text
    capture day: date
    ", "
    capture start: clock_time
    " to "
    capture finish: clock_time
```

**The meaning is substitution.** Using a snippet means exactly the same as
writing its steps at that point, with the scoping rules of §4. The compiler
may share work internally (§6.2). Even so, the result of every operation must
equal the result of the hand-inlined pattern. That equality is a test
requirement (§11).

**Names.**
- No name may be a SAFEX20 keyword or built-in word (`SFX-COMP-005`). This
  applies to snippet names, formal parameter names, `as` aliases and module
  prefixes. Names are single tokens and built-in phrases are keyword
  sequences, so a name can never extend or shadow a built-in phrase.
- An imported name must not equal a local name or another import
  (`SFX-MOD-003`). Use `as` (§7.1) to rename it.
- A file may use a snippet before declaring it, because the graph is
  resolved as a whole.
- A formal may not have the same name as a snippet in scope (`SFX-MOD-003`),
  and module prefixes count as names for that rule. A snippet that takes
  formals, passed bare as an argument, is `SFX-COMP-003`.
- `check snippet` on a snippet with formals checks it with each formal
  replaced by `any character`, as a lint only.
- Qualified capture paths are at most `max_capture_path_segments` (default
  8) segments long (`SFX-COMP-004`), and the lock is parsed under the
  source budgets.

## 4. Captures and scope inside snippets

**Lexical scope.** A reference resolves where it is written:
- A capture name inside a snippet body refers to that body's captures.
- A capture written inside an *argument* (§6) belongs to the **caller's**
  scope, and is qualified as the caller's captures are.
- Every use of a snippet is a separate **instance** with fresh internal
  capture identities. Two uses of the same snippet never share a capture,
  even when neither is captured.

**Qualified results.** Captured uses are what let one snippet be used twice
without its capture names colliding.
1. **Inside a captured use**, the snippet's own captures become sub-captures
   of the outer capture. In `meeting_slot` above, the result has:
   - `day`, `day.year`, `day.month` and `day.day`;
   - `start`, `start.hour` and `start.minute`;
   - `finish`, `finish.hour` and `finish.minute`.
2. **Inside an uncaptured use**, the snippet's own captures are left out of
   the **returned result**. A snippet used only for its shape never adds
   names to the result by surprise.
3. **Equality makes a capture count, even when hidden.** A capture that an
   equality primitive refers to (`the same text as`, `the same NAME`,
   `the same count of`, `at least as many … as`) is **result-bearing** for
   every check: the SAFEX20 §7 ambiguity check, and, for `the same text as`,
   the conditions of SAFEX20 §7.3. This holds whether or not it is returned, and it applies
   under a hidden per-instance name. Without this rule, a hidden capture's
   ambiguity would go unchecked, and the VM could keep the wrong thread and
   lose a match. Example: `snippet s: capture a: between 1 and 2 of "x",
   optional "x", the same text as a, "!"`, used uncaptured, on `"xxxx!"`.
   Here the rule makes the ambiguity in `a` an error.
4. **All SAFEX20 and SAFEX21 capture and placement rules apply to the linked
   pattern.**
   - `SFX-CAP-001` rejects duplicate qualified names.
   - `SFX-CAP-002` and SAFEX21 `SFX-IR-004` reject a capturing snippet used
     under any repetition that can match more than once.
   - The SAFEX21 §3.4 placement rules reject a snippet whose body contains a
     capture or an equality node, if it is used inside `before`/`after`,
     `all of`, `except` (either side) or `wrapped`.
5. **Qualified names are structured.** In the IR, a capture name is a path
   of segments, and each segment is checked against the name grammar. A dot
   inside a segment is impossible, so `day.year` can never be confused with a
   capture literally named `day.year`.
6. **Equality primitives may refer to qualified names**, as in
   `the same text as start.hour`. Every SAFEX20 §7.3 restriction applies,
   checked on the linked pattern.

## 5. Ambiguity at the seams

Two snippets that are each unambiguous can be ambiguous together. For
example, a snippet that ends in `digits`, followed by one that starts with
`optional digits`, can split `"123"` in several ways. So:
- The SAFEX20 §7 ambiguity check runs on the **linked** pattern, never on
  snippets one at a time (SFX-C1).
- The diagnostic names the seam: the two snippets involved, the path of uses
  that led there (for example `meeting_slot › start › clock_time`), and the
  shortest witness, using each front end's spans (SAFEX21 §9).
- `check snippet NAME` runs the same check on a snippet alone, as if it were
  a `whole text` pattern. It is a lint for library authors and is required
  for the standard library. It never replaces checking the linked pattern.

## 6. Snippets that take snippets: compile-time arguments

A snippet may declare formal parameters. Each argument is a step: a literal,
a named set, a snippet name, or a parenthesized step sequence.

```text
snippet list_of (item, separator):
    item, repeated, separated by separator

pattern version_list:
    whole text
    list_of (version, ", ")
```

- **Hygienic substitution.** Arguments are substituted as whole steps, never
  as text. A formal name inside the snippet refers only to its argument
  (`SFX-COMP-003` for a wrong number of arguments).
- **A formal is a step, never a function.** In v1 a formal cannot itself be
  applied to arguments: `item (x)` is rejected (`SFX-COMP-006`).
- **No run-time parameters in snippets (v1).** A snippet body cannot use
  `the text of NAME` (SAFEX20 §4.10), and a module cannot declare a
  `parameter` for export (`SFX-COMP-008`). Parameters belong to patterns,
  so two modules can never bind one host value to the wrong parameter.
- **Compile time only.** Snippet arguments are fixed in source. They are
  unrelated to SAFEX20 §4.10 run-time parameters, whose values are always
  literal text supplied at instantiation.

### 6.1 No recursion, checked before any substitution

The compiler first builds the finite graph of snippet **names**. It has an
edge from `s` to every snippet name that appears in `s`'s body *or* in any
argument written in `s`'s body. It rejects any cycle (`SFX-COMP-001`), with
the cycle in the diagnostic. This happens **before any argument is
substituted**, so the check always terminates and costs at most the size of
the source. It is conservative: a cycle through an argument position is
rejected even if substitution would never reach it.

Recursion would let a snippet describe arbitrarily deep nesting, which is
beyond SafeX's cost model. The bounded job people want recursion for, such as
balanced brackets to a fixed depth, is `nested … at most D deep` (SAFEX20
§4.9).

### 6.2 Size is computed symbolically, before anything is built

An acyclic graph can still expand exponentially. This can happen through
bodies: `a` uses `b` twice, `b` uses `c` twice, and so on. It can also happen
through arguments: `s1 (x)` uses `s2 ((x, x))`, which uses `s3 ((x, x))`, and
so on. Thirty levels of either give more than a billion nodes. So:
- **Affine sizes.** The size of each snippet `s` with formals `z_1..z_k` is
  an affine form `size_s(z) = base_s + Σ_f coef_{s,f} × z_f`. The compiler
  computes these bottom-up, in topological order of the name graph:
  - each node written directly in `s`'s body adds 1 to `base_s`;
  - each occurrence of a formal `f` adds 1 to `coef_{s,f}`;
  - each use `t(a_1..a_k)` in the body, or nested inside an argument, adds
    `base_t + Σ_g coef_{t,g} × size(a_g)`. Here `size(a_g)` is itself an
    affine form in `s`'s formals, so the effective count of a formal is
    multiplied through every level.

  All arithmetic is checked and saturates at the budget plus one.
- **One evaluation per pattern.** A pattern has no formals, so its size is a
  single number, computed once from the forms. Nothing is walked per
  instance, and sizes are computed on terms without capture identities, so
  the computation is linear in the size of the source.
- **The budget comes first.** The total is compared with
  `max_inline_expansion` (§9) **before** any linked IR is materialized.
  Overflow, or a total over the budget, is a typed `CompileLimit`
  (`SFX-COMP-004`), and nothing is allocated for it.
- **All linking work is bounded** by its own budgets (§9),
  `max_inline_expansion` and `max_inline_bytes`, and is not charged to
  `max_compile_steps`, which counts the work of the VM's checks on one linked
  pattern. Checks of a written step, such as comparing the stops of one list,
  are done once, not once per place a snippet puts the step.

Linking then produces one SAFEX21 IR tree, so the VM sees an ordinary
program. Composition needs no new VM instruction, and the linked program is
subject to the same modelled cost row as any other (SAFEX21 §12,
`P × K × (N + 1)`).

**Sharing at run time is a later option.** A VM could run a shared
sub-program with a call instruction and a bounded return stack. But a Pike VM
merges threads by program position, and the same position with different
return addresses cannot be merged. Making that correct and linear is an open
proof obligation (§13).

## 7. Modules and imports

### 7.1 Syntax

```ebnf
version_line = "safex" , integer , NEWLINE ;
import       = "use" , import_names , "from" , module_id , NEWLINE
             | "use" , module_id , "as" , name , NEWLINE ;
import_names = import_name , { "," , import_name } ;
import_name  = name , [ "as" , name ] ;
module_id    = QUOTED ;   (* grammar in §7.2 *)
```

```text
safex 1
use date, time from "std/datetime"
use "acme/identifiers" as ids
use order_number as order_ref from "acme/orders"

pattern shipment_line:
    each line
    capture id: ids.tracking_number
    spaces
    capture placed: date
```

- Every `.safex` file is a **module**, and its public snippets are its
  exports.
- `use NAMES from MODULE` brings in named snippets.
- `use MODULE as PREFIX` brings in every public snippet, reachable only as
  `PREFIX.name`.
- Patterns are not exported. A module that wants a reusable runnable pattern
  exports its body as a snippet.
- **Version line.** It pins the module's language version.
  - A module with no version line is read as **version 1, permanently**.
  - A module written for a version the core does not support is rejected
    before it is parsed further (`SFX-MOD-007`).

### 7.2 Module identifiers are names, not paths

A module ID is a logical name:
- it is made of segments of lowercase ASCII `a`–`z`, `0`–`9`, `-` and `_`,
  separated by `/`;
- each segment is at most 64 bytes, and there are at most 8 segments.

The grammar rejects (`SFX-MOD-001`):
- empty segments, `.`, `..` and a leading `/`;
- backslashes, `:`, `%`, URLs and drive letters;
- **Windows reserved device names** as a segment, with or without an
  extension: `con`, `prn`, `aux`, `nul`, `com0`–`com9` and `lpt0`–`lpt9`.

IDs are lowercase ASCII only, so case-insensitive file systems and Unicode
normalization cannot make two IDs refer to the same module. A module ID never
becomes a native path inside the core.

**`std/` is reserved, and enforced.** Standard modules are compiled into the
core as data. The core **never** passes a `std/…` ID to a host loader. An
unknown `std/…` ID fails (`SFX-MOD-001`) without consulting the loader, so no
host loader can shadow the standard library.

### 7.3 Loading is an injected, bounded capability

The core declares one capability in `required_capabilities.json`:

```text
ModuleLoader.load(module_id, max_bytes)
    -> bytes | NotFound | TooLarge | HardLinked | Refused
```

- **The core never acquires a loader itself.** The host injects one at the
  application boundary. The core never constructs a loader and has no
  default (repo rules 16–18, VER00 §8.6.4).
- **Bounded reads.** The core passes `max_bytes`: the remainder of
  `max_total_source_bytes`, capped by the per-module source limit. A loader
  reads **at most `max_bytes + 1` bytes** and returns `TooLarge` if there is
  more. It never reads a whole file first and checks it afterwards. The core
  does not rely on the loader for this. It rejects any returned buffer longer
  than `max_bytes` (`SFX-MOD-006`), whatever the loader reported.
- **SafeX touches no file system.** It compiles from strings. The host
  supplies module bytes, for example through `MemoryLoader` or from sources
  embedded in the application. A file-system loader is the host's
  responsibility. SafeX ships none for now. A reference directory loader will
  return on the forthcoming host file-system interface spec, which is still to
  be written.
- **Requirements for a future directory loader.** None of this is shipped
  behaviour. A directory loader that claims to meet this spec must be bound to
  one root and must:
  - resolve every ID **relative to a root handle opened once**. Acceptable
    mechanisms are `openat2` with `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS`,
    a component-by-component walk with `O_NOFOLLOW`, or an equivalent
    capability-handle library. It must never canonicalize a path, check a
    prefix, and then open it, because that sequence can be raced;
  - refuse **every** symlink, junction and reparse point, not only those that
    point outside the root;
  - open without blocking. It must then check, **through the opened handle**,
    that the target is a regular file, and refuse FIFOs, sockets and devices;
  - refuse, by default, a file with more than one name (a **hard link**,
    `st_nlink > 1`), since another of its names may be outside the root. The
    handle's count alone can be raced by a writer in the directory, so the
    name must be asked too, after the handle: it must have the same device and
    inode as the open handle, and `st_nlink == 1`. A module replaced while it
    is being opened is then refused. A host may opt out, and then neither
    refusal is made;
  - not take those two answers at face value, because a rename over a name is
    visible half done: the replaced file's link count goes down **before** the
    name means the new file, and in between an outside file has "one name"
    while the module's name still means it. After asking the handle and before
    asking the name, the loader must **wait for a change of that directory in
    progress** (one read of the directory, whose contents are discarded and
    nothing listed), then, after waiting once more, ask the **handle again**
    and refuse if it has more than one name or its change time has moved. The
    read needs directory-list authority (`getdents64` under a system-call
    filter), which the manifest must declare;
  - state what these checks do not cover. They describe the file at the moment
    of the load, not its history, so at least these remain:
    - a writer racing the load with hard links is stopped only as far as the
      system allows an onlooker to see. The wait depends on the kernel holding
      the directory's lock across the whole rename. That was observed on Linux
      6.18 with ext4 and is an implementation detail, not an interface; xfs,
      btrfs, tmpfs and overlayfs are untested. A hard-link race test must be
      rerun after a change of kernel or file system. The second look at the
      handle depends on every link, unlink and rename stamping a new change
      time, which coarse time stamps (Linux before 6.13, some file systems) do
      not give within one tick, and the count and the time are not updated as
      one. Network and user-space file systems give neither assurance. The
      refusals are defense in depth, not a guarantee
      ([the lesson](../../lessons.d/a-rename-is-visible-half-done-the-replaced-file-s-link-count.md));
    - a file system mounted under the root, bind mounts included, is followed
      into;
    - an outside file whose original name is later removed or replaced becomes
      loadable through a link made earlier. No race is needed, and a loader
      cannot detect it (CWE-62, CWE-200);
  - map an ID to `<root>/<id>.safex` and nothing else;
  - fail closed (`SFX-MOD-006`) on an ID that would exceed the platform's path
    limit;
  - declare the file-system authority it uses in its own capability manifest;
  - be deployed with a root that no untrusted party can write, because the
    refusals above cannot be proved against a concurrent writer.
- **The reference in-memory loader** serves tests and bindings that embed
  their modules.
- **No fetching.** There is no network loader, and no core feature fetches
  anything.
- **Fail closed.** Loader failure fails closed (`SFX-MOD-006`). The compiler
  never falls back to another source for the same ID.

### 7.4 Resolution and pinning

- **Loading.** The compiler loads modules breadth-first under the budgets of
  §9, builds the import graph and rejects import cycles (`SFX-MOD-002`). Only
  then does it resolve names and build the snippet graph (§6.1).
- **Diamonds are shared.** A module imported along two paths is loaded and
  parsed once.
- **Pinning with a lock.** A host may supply a **lock**, which records:
  - the core version;
  - the standard-library version;
  - a map from each module ID to the SHA-256 of its source bytes.

  With a lock:
  - the compiler hashes **the exact buffer it will parse**, and compares
    the hash **before parsing or echoing any of it**;
  - a mismatch, an unlisted module, or a different core or standard-library
    version is an error (`SFX-MOD-004`), and nothing from the module reaches
    a diagnostic.

  Without a lock, `explain` reports that the module set is unpinned. Release
  builds of consumers should always pass a lock.
- **`explain` prints the resolved set:** each module ID, its hash, and the
  names taken from it.

### 7.5 Untrusted modules

A module's text is untrusted compiler input, like any SafeX source
(SAFEX00):
- Each module counts toward the source, parse and AST budgets, cumulatively
  across the module set.
- SAFEX20 §3's lexical rules apply, including the rejection of raw bidi and
  invisible characters.
- Importing a module grants it nothing, because a module contains no code.
  It is a design requirement that the worst a malicious module can do is:
  - consume compile budgets until the compile fails with a typed error;
  - be rejected by a check;
  - describe the wrong text, which a lock protects against.

## 8. Composing across front ends

The native extensions (SAFEX21 §11) expose snippets as values, so a team can
compose without writing SafeX source:

```text
date  = std.datetime.date
clock = safex.snippet("clock_time", source)
slot  = safex.pattern("whole text", capture("day", date), ", ", capture("start", clock))
```

- A snippet value carries SAFEX21 IR, not a compiled program. Building a
  pattern from snippet values runs the full compile and every check.
- **Provenance is recorded by the core.** Every IR node records which front
  end produced it. The core assigns provenance from the entry point that
  received the node, for example `safex`, `regex:ecmascript` or
  `serialized:<declared front end>`. It never trusts a provenance label
  inside a payload, so serialized IR can never count as SafeX-only. `explain` prints the provenance, and so does the `CheckedPattern`.
- **Mixing front ends is rejected by default** (`SFX-COMP-007`). This covers
  composing a fragment from a front end whose declared policies (SAFEX21
  §4.2) differ from the outer pattern's. It also covers a fragment that
  contains anything outside the `safex` vocabulary: a non-`safex` line
  family, a dialect case mode or a dialect word table.
  - Without this rule, a Ruby `\d+$` fragment would keep `end-of-line(lf)`
    inside a SafeX `at the start of the text` pattern and accept
    `"123\n<script>"`.
  - A leftmost-first `a|ab` would also silently change meaning under
    leftmost-longest.
- **Explicit mixing.** An outer pattern can allow mixing only by declaring
  `mixed provenance` as a line after its scope (SAFEX20 §4.1), or the
  `allow_mixed_provenance` option in the builder API. Even then, every fragment keeps its own assertion
  families, case modes and word tables. `explain` lists every place where
  the meaning under the outer policies differs from the fragment's own
  front end.
- **CI must check provenance, not just policies.** The planned CI rule
  (SAFEX20 §13) must check provenance as well as policies. A pattern with `mixed provenance`
  never counts as SafeX-only.

## 9. Budgets

All SAFEX00, SAFEX20 §9 and SAFEX21 budgets apply to the linked pattern. This
spec adds:

| Budget | Counts | Error |
|---|---|---|
| `max_inline_expansion` | Total IR nodes after linking, computed symbolically before materialization (§6.2) | `CompileLimit` (`SFX-COMP-004`) |
| `max_use_depth` | Longest chain of snippet uses | `CompileLimit` (`SFX-COMP-009`) |
| `max_modules` | Distinct modules loaded | `CompileLimit` (`SFX-MOD-005`) |
| `max_import_depth` | Longest import chain | `CompileLimit` (`SFX-MOD-005`) |
| `max_total_source_bytes` | Source bytes across all loaded modules, enforced through the loader's `max_bytes` (§7.3) | the loader's `TooLarge` (`SFX-MOD-006`) |
| `max_inline_bytes` | Bytes of literals and names in the linked tree | `CompileLimit` (`SFX-COMP-004`) |

Linking is bounded by these budgets and is not charged to `max_compile_steps`
(§6.2).

## 10. Diagnostics

| ID | Meaning |
|---|---|
| `SFX-COMP-001` | A cycle in the snippet-name graph |
| `SFX-COMP-003` | Wrong number of snippet arguments |
| `SFX-COMP-004` | Linked size over `max_inline_expansion`, or arithmetic overflow |
| `SFX-COMP-005` | A name that is a keyword or built-in word |
| `SFX-COMP-006` | A formal applied to arguments |
| `SFX-COMP-007` | Mixed front-end provenance without `mixed provenance` |
| `SFX-COMP-008` | A run-time parameter used inside a snippet, or exported by a module |
| `SFX-COMP-009` | A chain of snippet uses deeper than `max_use_depth` |
| `SFX-MOD-001` | An invalid or reserved module ID, or an unknown `std/` module |
| `SFX-MOD-002` | An import cycle |
| `SFX-MOD-003` | A name collision between imports or with a local name |
| `SFX-MOD-004` | A lock mismatch, an unlisted module, or a version mismatch |
| `SFX-MOD-005` | Too many modules, or imports too deep |
| `SFX-MOD-006` | Loader failure, including `TooLarge` |
| `SFX-MOD-007` | An unsupported language version |

## 11. Acceptance evidence

1. **Substitution equivalence.** For generated snippet graphs, including
   ones with arguments, the linked IR equals the hand-inlined IR apart from
   spans. Both give identical results on generated inputs.
2. **Exponential growth.** Each case is rejected with `SFX-COMP-004`:
   - a 30-level body-doubling graph;
   - a 30-level argument-doubling graph.

   A metering test shows that rejection happens before any allocation
   proportional to the expansion.
3. **Cycles.** Each is rejected with the cycle in the diagnostic:
   - direct, indirect and argument-position snippet cycles;
   - import cycles.
4. **Captures.** The tests cover:
   - qualified names for captured uses;
   - hidden captures for uncaptured uses;
   - `SFX-CAP-001` on a qualified collision;
   - `SFX-CAP-002` through a snippet and through a parenthesized argument;
   - lexical scoping of captures written in arguments;
   - an argument containing a capture that the body places twice, rejected
     by `SFX-CAP-001`;
   - two uncaptured uses of one snippet;
   - **the hidden equality capture of §4.3**, which must be rejected as
     ambiguous on `"xxxx!"`;
   - a mutation control: a checker that ignores hidden equality captures,
     which this test must catch.
5. **Seams.** Each `SFX-AMBIG-*` kind arising only at a seam, with the use
   path in the diagnostic.
6. **Module IDs and loaders.** The tests cover:
   - every forbidden ID form, including Windows device names;
   - an oversized module, which the core must refuse;
   - deferred until a directory loader exists: that it reads at most
     `max_bytes + 1` bytes of an oversized file, a FIFO, a device and a socket
     under the root, a symlink inside the root, a junction, hard links, and
     symlink-swap and hard-link races;
   - loader failure with no fallback;
   - a lock mismatch, an unlisted module, and a core or standard-library
     version mismatch, each detected before any byte is parsed or echoed;
   - a diamond import loaded once;
   - a `std/` ID never reaching the loader;
   - budgets at the limit and one past it.
7. **Placement through snippets.** A snippet with a capture or equality node,
   used inside `before`/`after`, `all of`, `except` or `wrapped`,
   is rejected after linking.
8. **Provenance.** The tests cover:
   - a Ruby fragment inside a SafeX pattern, rejected with `SFX-COMP-007`;
   - the same fragment under `mixed provenance`, accepted, with the
     difference listed by `explain`;
   - provenance printed on the `CheckedPattern`.

### 11.1 Independent admission is not composition authority

Keep explicit regressions in addition to the independent-inliner properties:

- Two independently linted optional fragments, captured on opposite sides of a
  join, must still receive the combined ambiguity refusal.
- Two fragments individually within an expansion limit must be refused if their
  combined linked expansion exceeds that same call-wide limit.
- Hiding a snippet's captures from returned results must not erase placement
  checks when the snippet is composed inside repetition.
- An injected loader refusal must terminate both compile and inert-IR paths,
  with no fallback. Parameter admission runs before invoking that collaborator.

`lower_ir` returns a public inert Pattern, not checked execution authority. A
candidate that passes source linking must still enter CheckedPattern::compile;
standalone snippet lint results cannot waive any of its validators or budgets.
These finite regressions do not activate the proposed cross-frontend provenance
composition in §8 and do not prove the absence of all composition bugs.

## 12. Evidence status

Every claim here is held to the VER ladder exactly as SAFEX21 §12 describes.
`modelled` means tests exercise the claim and nothing has proved it.

### 12.1 Claims

| Claim | Required evidence (VER rung) | Status |
|---|---|---|
| Linking equals hand-inlining | Property tests against an independent inliner; proof | `modelled`: `tests/modules_law.rs`, with broken inliners it must catch; no proof |
| Independent admission cannot waive joined checks | Explicit join/budget/placement/loader regressions; proof | `modelled`: `tests/composition_joins.rs`; no proof; cross-frontend composition remains not-live |
| Expansion is rejected before allocation (CWE-400, CWE-770) | Metering tests; fuzzing of snippet graphs; `heap` bound proof | `modelled`: `tests/modules_memory.rs`, fuzz target `parse_modules`; no bound proof |
| Every snippet and import cycle is rejected, and the check terminates | Unit and property tests; proof | `modelled`: `tests/modules_hostile.rs`; no proof |
| Hidden equality captures are checked | Oracle with a mutation control; proof | `not-live`: the VM runs no equality step yet. The §4.3 example is refused by `SFX-PRIM-006` |
| Module IDs never become unsafe paths (CWE-22) | Unit tests (§11.6); fuzzing | `modelled`: the ID grammar in `safex-lang` |
| A directory loader stays beneath its root (CWE-22, CWE-59, CWE-367) | Capability audit (E0); attack tests (§11.6); locked-box observation | deferred: SafeX ships no directory loader |
| The loader never over-reads or blocks (CWE-400) | Attack tests; fuzzing | `modelled` for the core refusing a longer buffer; what a host loader reads, or whether it returns, is the host's (there is no timeout) |
| The lock is checked before parsing | Unit tests; fuzzing | `modelled` |
| Mixed provenance is rejected unless declared, and provenance comes from the entry point | Unit and property tests | `not-live` |
| A hostile module can only consume budgets, be rejected, or describe the wrong text | Cumulative-budget tests across modules; fuzzing of hostile module sets | `not-live` |

| CWE | How it is met | Tests | Left open |
|---|---|---|---|
| 22 path traversal | A module ID is a validated name with no `.` | `module_names_are_names`, `bad_names_never_reach_a_loader` | How a loader maps a name to storage is the host's to get right |
| 59 link following | SafeX opens no file (§7.3) | Deferred with the directory loader | A host's file-system loader is the host's to get right; §7.3 lists what one must do to claim this spec |
| 367 check/use race | Each ID is loaded once and the hashed buffer is the parsed one | `a_module_is_read_once_and_what_is_hashed_is_what_is_parsed` | Content can change between two compilations; a lock detects it |
| 400, 770 resource use | Module, depth, byte, token, size and argument budgets; sizes computed before building; each ID loaded once | `tests/modules_memory.rs`, `tests/modules_hostile.rs` | No time limit on a loader |
| 674 recursion | Import and snippet cycles are found with explicit stacks; substitution is bounded while it runs | `import_cycles_of_every_length`, `the_documented_stack_is_enough_for_the_deepest_linking` | The stack figures are measured, not proved |
| 1007 confusable names | Module IDs and names are lowercase ASCII; duplicate and colliding names are errors | `similar_module_names_are_different_modules`, `module_names_are_names` | `a-b` and `a_b` are different, legal modules; a lock and `explain` show which was read |

### 12.2 Decisions

Where this document is silent, the implementation refuses:

1. **An argument a snippet never uses is an error** (`SFX-COMP-003`): it would
   never be checked.
2. **Only the file being compiled has parameters.** A module that declares a
   `parameter` or uses `the text of` is refused (`SFX-NAME-001`); it takes an
   argument.
3. **A use is captured only when it is the whole body of the capture**, itself
   or through a formal. In `capture d: date as a whole word` or
   `capture d: optional date`, the snippet's captures are hidden.
4. **Exceeding `max_total_source_bytes` is `SFX-MOD-006`**, the loader's
   `TooLarge`, not a separate input limit.
5. **`max_inline_expansion` counts linked steps** rather than IR nodes. Added:
   `max_inline_bytes` (1 MiB of literals and names), at most 8 arguments to a
   snippet, and a linked tree at most 64 deep.
6. **A loader has no timeout.** The core has no clock or threads, so "do not
   block" is part of the loader's contract.
7. **A lock is consulted only for imports.** The core version is the crate's
   version; the standard-library version is `"0"` until there is one.
8. **The core's `required_capabilities.json` stays empty.** The manifest has no
   category for an injected interface; the `ModuleLoader` trait is the
   declaration. SafeX ships no file-system loader until the forthcoming host
   file-system interface spec exists (§7.3).
9. **One finding per module step.** A diagnostic that repeats across instances
   of one snippet is reported once, with one of the paths.
10. **Patterns in an imported module are resolved but not compiled.**

Not implemented: §8 (snippet values, provenance, `mixed provenance`,
`SFX-COMP-007`); there is no second front end to mix. There is no `std/`
module, so every `std/` import is `SFX-MOD-001`.

## 13. Open questions

- **Run-time sharing.** Can a call instruction with a bounded return stack
  keep Pike-VM thread merging and the linear bound? If so, large libraries
  could share code instead of inlining it. This needs a proof before it is
  specified.
- **Keyword spelling.** `use … from`, `snippet`, `private`, `as` and
  `mixed provenance` are proposals. The SAFEX20 §12 readability study should
  test them.
- **Package distribution.** This spec does not cover how third-party SafeX
  modules are published and versioned, for example inside npm, PyPI or crates
  packages with a lock generated at install time.

### Root-source admission

`max_total_source_bytes` includes the root file. Reject an oversized root
before parsing it, computing its line table or copying its source. The
independent per-source limit remains an additional bound, not a replacement
for the total-source budget.
