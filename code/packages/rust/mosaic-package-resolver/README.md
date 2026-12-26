# mosaic-package-resolver

Component-reference resolver for Mosaic packages, implementing **UI29 §4.4**
(Mosaic Primitive Kernel — "Resolving a component reference").

The Mosaic compiler is told, by some user component's `.mll` file, that
*"the tag `Grid` appears here."*  The resolver answers exactly one question:

> *What is `Grid`?*

There are exactly three answers:

| Answer                 | Meaning                                                          |
|------------------------|------------------------------------------------------------------|
| `Resolution::Kernel`   | a UI29 §2.1 kernel primitive (`Box`, `Row`, `For`, `HostInput`…) |
| `Resolution::Component`| a component exported by a package this user depends on           |
| `None`                 | the tag is unknown — neither kernel nor any declared dependency  |

The third case is the compiler's cue to emit a *"no such tag"* error to the
user.  The first two are the cue to lower the tag (kernel) or recurse into
the package's compiled artifact (component).

## How it fits in the stack

```
                ┌──────────────────────────────────┐
                │  user-component .mll             │
                │    Grid (rows: slot: data, …)    │
                └──────────────┬───────────────────┘
                               │  "what is `Grid`?"
                               ▼
                ┌──────────────────────────────────┐
                │  mosaic-package-resolver         │  ← this crate
                │  (kernel set ∪ deps' exports)    │
                └──────────────┬───────────────────┘
                               │
                  ┌────────────┴────────────┐
                  ▼                         ▼
        Kernel → backend emitter   Component → recurse into pkg-grid
```

The resolver consumes:

1. The user's package root (a directory containing a `mosaic-package.toml`).
   If no manifest exists, the resolver still answers kernel questions — it
   just has no component table to consult.
2. A **package search path**: a list of directories where Mosaic packages
   live.  In this repo that's typically `code/packages/`.

It produces a `Resolver` whose `resolve(tag)` is a fast `HashMap` lookup.

## Worked example

```rust
use std::path::PathBuf;
use mosaic_package_resolver::{build, Resolution};

let user_root = PathBuf::from("path/to/user/package");          // has its own mosaic-package.toml
let search    = vec![PathBuf::from("code/packages")];

let resolver = build(&user_root, &search).expect("resolver builds");

// Kernel primitive — always resolves.
assert!(matches!(resolver.resolve("Box"), Some(Resolution::Kernel)));

// Component declared by a dependency.
if let Some(Resolution::Component { package, component, .. }) = resolver.resolve("Grid") {
    println!("`Grid` lives in {package}, exported as {component}");
}

// Unknown tag.
assert!(resolver.resolve("Definitely-Not-A-Real-Tag").is_none());
```

## What the resolver detects as an error at *build* time

| Error                          | When it fires                                        |
|--------------------------------|------------------------------------------------------|
| `DependencyNotFound`           | a name in `[dependencies]` was not in any search path |
| `BadDependencyManifest`        | a `mosaic-package.toml` (`<user>` for the consumer's own) failed to parse, or was refused unread: over 256 KiB, not a regular file, a link out of its package or to nothing |
| `VersionMismatch`              | dependency's `[package].version` fails the declared requirement |
| `DuplicateExport`              | two dependencies export the same component name     |
| `Io`                           | filesystem read error                                |
| `ReadLimitExceeded`            | the manifests read so far would pass `build_with_read_limit`'s total (16 MiB for `build`) |
| `BudgetExceeded`               | the composed tree would exceed its `ResolveBudget` (see below) |

Unknown-tag-at-resolve-time is **not** an error — `resolve()` returns
`None` and lets the *compiler* decide what to do (typically: emit a
"no such component `Foo` (did you mean `Bar`?)" diagnostic).

## Inlining `pkg::P::C` call sites: required slots

`LayoutPackageResolver` replaces each `pkg::P::C ( … )` node in a compiled
layout with `C`'s own layout, rewriting `C`'s `slot:` references to the
values bound at the call site (UI34 §5.1).

Before it substitutes anything, it checks every call site against `C`'s
interface. Each slot `C.mil` declares without a default must be bound
(UI13 §1). Otherwise the result is `SlotBindingMissing` (UI34 §7):

```
// mosaic-pkg-lib/src/Card.mil       // ProbeApp.mll
component Card {                     layout ProbeApp { Column [ app-root ] {
  slot title : text ;                  pkg::mosaic-pkg-lib::Card ( title: slot: heading )
  slot hint  : text ;      ← required } }
  slot tone  : text = "" ; ← optional
}

`ProbeApp` mounts `pkg::mosaic-pkg-lib::Card` at Column[app-root] >
pkg::mosaic-pkg-lib::Card#1 without binding its required slot `hint`;
bind `hint` at the call site, or give it a default in Card.mil
(`slot hint : <type> = <value> ;`)
```

- An omitted slot with a default takes the default.
- The slot that the layout's `slot: <name>` child mount names is filled by
  the caller's children, so it needs no binding. Every other `node` or
  `list<node>` slot is read as a prop, so it does need one.
- An emit the call site does not forward is dropped.
- A call-site prop that names no slot or emit of `C` is ignored. It never
  rewrites anything.
- Every miss in the whole tree is reported at once, as
  `LayoutResolveError::Multiple`. That includes misses inside the layouts
  of the packages it reaches. At most 100 are listed, followed by
  "… and N more".

When a package component is loaded, its own names are checked too:

- **Free names in expressions.** Every free name must be a declared slot,
  a `For` `as:`/`index:` binding in scope, or `true`/`false`. Otherwise
  the result is `UndeclaredExpressionIdentifier`. Without this check,
  `If ( when: ( hint > 0 ) )` with no `slot hint` would compile, and after
  inlining would read the consumer's `hint`.
- **Bare NAME prop values.** `Text ( content: title )` lowers to a
  variable on React (`{title}`) and HTML (`{{title}}`), so a bare NAME is
  checked like an expression name. Exempt are `true`/`false`, the kernel's
  enum positions (`moslayout_compiler::KEYWORD_LITERAL_PROPS`, such as
  `axis: both` or `a11y-role: heading`), and, at a call site, one of the
  declared values of the `one-of` slot it binds. A bare NAME that names one
  of the component's own slots becomes `slot: <name>`, so it takes the call
  site's binding. That includes forwarding: `Badge ( tone: tone )`.
- **`one-of` values.** A `one-of` value bound at a call site (`tone: loud`)
  reaches the callee as the string `"loud"`, except in an enum position,
  where it stays a bare value. It is never a variable.
  - Afterwards, expressions that have become constant are evaluated:
    `( "loud" == "calm" )` becomes `false`. TypeScript rejects that
    comparison as written.
- **The child-mount slot.** It may be read only at the mount. A read
  anywhere else is `ChildMountSlotReferenced`, because nothing ever binds
  that slot by prop.
- **Loop variables.** Inside a `For`, a name that matches the loop's
  binding is the loop variable, and substitution leaves it alone.
- **Hygiene.** The names the consumer passes in (bound values, and the
  children it splices into a mount) keep meaning the consumer's names. If a
  callee `For` binds the same name, so that substitution would put the
  consumer's `row` inside the callee's `For ( …, as: row )`, the callee's
  binding and its uses are renamed first (`row` → `row-in1`). A binding
  that captures nothing keeps its name (UI29 §3.4).

The check reads the interface rather than the layout, because an unbound
name that survives substitution means a slot of the *consumer*. It was
then either silently captured by a consumer slot with the same name, or
left in generated code as an undeclared identifier.
(`mosaic-unbound-slot-semantics-v1.md` §1.3 has the probes.)

## Version requirements

A `[dependencies]` value is checked, not ignored
(mosaic-package-publishing-v1 §7.4). A bare `"0.16.0"` is a caret
requirement (`>=0.16.0, <0.17.0`; `>=1.2.3, <2.0.0` from 1.0.0 on) and
`"=0.16.0"` is exact; `mosaic-package-manifest` refuses every other form.
The resolver compares the requirement with the `[package].version` of the
package it actually found, and fails on a miss:

```text
task-app requires mosaic-pkg-toolkit "0.15.0" (>=0.15.0, <0.16.0), but found
mosaic-pkg-toolkit 0.16.0 at …/mosaic-pkg-toolkit; help: update the
requirement in …/task-app/mosaic-package.toml
```

Both locators check:

- `build()` checks the consumer's direct dependencies
  (`ResolveError::VersionMismatch`).
- `LayoutPackageResolver` checks the `[dependencies]` of every package it
  inlines from, and `check_dependencies(&manifest, &path)` checks the
  consumer itself (`LayoutResolveError::VersionMismatch`). A declared
  dependency missing from the search path is not a version error there;
  a layout that references it still fails with `PackageNotFound`.

Lookup is by name, so a build holds one version of each package and every
requirer is checked against it. The `every_repository_requirement_is_satisfied`
test walks every `mosaic-package.toml` in the repository and runs both
checks, so a stale requirement fails this crate's tests with the file to
fix. (The build tool reruns those tests only when this crate or its
dependencies change; a package build reaches the same check through
`mosaic-package-artifact-builder`.)

## Declared dependencies

A `pkg::P::C` call site must name the referencing package itself or one of
its declared `[dependencies]` (mosaic-package-publishing-v1 §10 Phase 1b).
Otherwise the result is `UndeclaredPackageReference`:

```text
`ProbeApp` mounts `pkg::mosaic-pkg-lib::Card` at Column[app-root] >
pkg::mosaic-pkg-lib::Card[hero], but `mosaic-pkg-lib` is not a declared
dependency; add `mosaic-pkg-lib = "0.1.0"` to [dependencies] in
…/probe-app/mosaic-package.toml
```

Without this check, any package on the search path could be inlined. Its
version was never checked, and the build tool, which takes its edges from
`[dependencies]`, never rebuilt the consumer when the package changed.

- **Inside a package component**, the call sites are checked against that
  package's own manifest. This always happens.
- **In the layout being resolved**, the call sites are checked only when
  the caller names the consumer:

  ```rust
  let resolver = LayoutPackageResolver::new(search_paths)
      .with_consumer(&manifest, &package_root.join("mosaic-package.toml"));
  ```

  `mosaic-package-artifact-builder` does this for every package build.
  Without `with_consumer`, the consumer's own references are accepted, as
  before.
- `pkg::<self>::C` is allowed. The artifact builder qualifies a package's
  bare sibling references to that form.
- Each undeclared package is reported once per manifest, at its first call
  site. The message suggests the version found on the search path.
- It runs in the same pre-substitution walk as `SlotBindingMissing`, so
  both kinds of error come back together in one `Multiple`.
- `every_repository_layout_binds_every_required_slot` resolves every
  exported layout in the repository with its own manifest as the
  consumer, so an undeclared reference fails this crate's tests.

## Composition budget (#22272)

Inlining `pkg::P::C` call sites multiplies. A chain of packages that each
nest 40 deep composes 8,000 levels. A diamond (each component mounting the
next one twice) doubles the tree at every package. Before the budget, a
small, valid-looking package set:
- aborted the process on stack overflow (a 201-package chain), or
- exhausted memory (a 30-level diamond).

`ResolveBudget` caps what one resolution may build (UI34 §5.1.1):

| limit            | default | what it counts                                   | real apps today |
|------------------|---------|--------------------------------------------------|-----------------|
| `max_depth`      | 64      | nesting depth of the *composed* tree, and the longest mount chain | 20 |
| `max_nodes`      | 100,000 | nodes the composed tree would hold               | 435             |
| `max_components` | 1,024   | distinct `pkg::P::C` asked for, each counted once; also the most one layout may mount | under 30 |
| `max_bytes`      | 8 MiB   | text the mounts write: tags, part names, prop names and values | 22 KB (EngramApp) |
| `max_read_bytes` | 16 MiB  | bytes of package files one resolver reads (manifests, `.mil`, `.mll`), each read and compiled once | 544 KB (every Mosaic source in the repository) |

Going over a limit returns `LayoutResolveError::BudgetExceeded`. The error
names the limit, its value and the mount chain that reached it, for
example:
`pkg::A::C0 > pkg::A::C1 > … 184 more … > pkg::A::C199`.
The chain is capped at 16 printed entries, so the message stays bounded
however deep the attack goes. A cycle is printed the same way.

Two shapes add components without adding depth, and both are bounded:
- an **alias** (`layout A { B }`) adds a link to the mount chain and no
  depth. The chain is held to `max_depth` too, so 1,000 aliases are
  refused at link 65 instead of recursing 1,000 times;
- **forwarding** (`layout Card { Surface { Column { slot: children } } }`)
  inlines a chain of components at one node, each carrying what came
  before as children. Every substitution measures what it is about to
  splice (height and node count) and is refused if that cannot fit, so a
  forwarding chain is stopped at the link that would pass a limit, before
  that link is built.

Nodes are not the only thing that grows. Binding copies a value into
every place a callee reads it, and pastes a bound expression into every
expression that reads it, in brackets. Seven components that each read
their slot ten times in one expression built 152 MB in a seven-node tree
(#22352). So text is budgeted too:
- each mount is charged its callee's size before copying it, then each
  binding's growth before the grown value is built, so nothing past
  `max_bytes` is ever allocated;
- a number is charged the text emitters print for it (`Display`, in full
  decimal: `1e308` is 309 characters), not the 8 bytes it is stored in
  (#22377, `tests/bytes.rs`);
- an expression that substitution makes deeper may nest (brackets plus
  pending `!`s) at most `max_depth` levels, or as deep as its own file
  wrote it. Backends parse expressions recursively; the XAML one
  overflowed 1 MB between 800 and 1,600 levels.

Bookkeeping is bounded as well:
- each package's exports are read into a shared set once per resolver,
  so a manifest listing 20,000 names costs a lookup per check, not a copy
  and a scan per mount (#22353, `tests/exports.rs`);
- the search path is read once per resolver into a name → directory
  index, so a missing package is a lookup, not a rescan of the path
  (#22355, `tests/search_index.rs`). A package added during a resolver's
  lifetime is seen by the next resolver.
- the required-binding check counts the required slots a call site leaves
  unbound (a set lookup per prop), and builds an error only while the
  report has room. 40 million misses cost one count per call site, not 40
  million errors (#22372, `tests/binding_walk.rs`).
- writing the package name into the tree is charged before it is
  written: `pkg::P::` before each local reference, and `-mN` after each
  part a repeat mount renames. A package name is at most 214 bytes
  (`mosaic-package-manifest`), so a package with a longer one is never
  found (#22373, `tests/package_name.rs`).
- a mount costs O(its call-site props + the defaults its layout reads),
  not O(its callee's slots): interfaces are shared records with `one-of`
  values as sets, and a component keeps only the defaults its layout
  names (#22374, `tests/mount_cost.rs`).
- a hygiene rename finds its fresh `<name>-in<n>` from a counter kept per
  name (by camelCase spelling), not by rescanning every name taken, and
  renames all of a loop's capturing binders in one walk of its body
  (#22375, `tests/hygiene_cost.rs`). The analyzer refuses a `For` that
  repeats `each:`, `as:` or `index:` (#22424).
- a walk that tracks the names in scope keeps them in one set, changed
  in place: a `For` adds what it binds and takes it out after its body.
  Nothing copies a scope, so 60 nested loops over 50,000 nodes, or 59
  around 30,000 sibling loops, cost about one loop
  (`tests/hygiene_cost.rs`).
- the capture check finds each bound value's names once per mount. A
  loop's body yields the set of bindings it reads, each once however
  often it is read, and the loop's binders are looked up in those
  bindings' names and, in place, in the caller's child names. K reads of
  a V-name value under D loops cost O(K + V) per loop, not
  O(K × V × D) (#22434, `tests/read_cost.rs`).
- every name an error holds is at most 128 bytes
  (`MAX_ERROR_NAME_BYTES`), and a call site keeps its last 8 segments
  (`MAX_CALL_SITE_SEGMENTS`), so one error is a few KiB however long the
  names and paths in a package are (#22376, `tests/error_size.rs`).

Errors are bounded and safe to log (#22354, `tests/error_bounds.rs`).
An error keeps at most 8 of a package's exports plus a count, and at
most `MAX_ERROR_DETAIL_BYTES` (4 KiB) of compiler, manifest or I/O
detail. It prints paths, details and expressions with control and bidi
characters escaped as `\u{…}`.

The files a package supplies are bounded too: each manifest is parsed
once per resolver (not once per mount), and a manifest over
`MAX_MANIFEST_BYTES` (256 KiB), a component source over `MAX_SOURCE_BYTES`
(1 MiB), or anything that is not a regular file is refused unread.

Every file is read from inside its own package (#22496). A package is a
directory someone else wrote, and any file in it can be a link. The
resolver resolves each link, and reads the file only if it lands inside
the package's directory. A link out of the package and a link to nothing
are refused unread with one message ("resolves outside its package, or to
nothing"), which names neither where the link points nor whether that
exists: otherwise a package could probe this machine's files through its
errors. This holds for `build()` as for the resolve path: before #22496,
`build()` read a dependency's manifest wherever its link led, and a parse
error quoted the file's first line.

The read itself cannot be redirected by swapping the file (the
review of #22496 reproduced both races below before they were closed):

- it is checked with `lstat`, so a link is seen as a link;
- on Linux (x86_64, x86, aarch64, arm, riscv64, powerpc, powerpc64,
  s390x, loongarch64), Android (x86_64, x86, aarch64, arm, riscv64) and
  Apple systems (macOS, iOS, tvOS, watchOS, visionOS) it is opened with
  `O_NOFOLLOW`, so a file swapped for a link after its check fails to
  open, and `O_NONBLOCK`, so a file swapped for a FIFO cannot block the
  open (the flag values are constants in one table in the crate, each with
  where it was read; a test pins every target's numbers on any host, but
  only the host's own are tried against a kernel);
- the open handle is checked again: a regular file within the limit and,
  on Unix, the same device and inode the first check saw.

What this does not stop: a *directory* above the file swapped for a link
between the check and the open. Closing that needs the reads behind an
injected filesystem interface that opens relative to a held directory
handle (CLAUDE.md rule 17), recorded as a follow-up. Off Unix, std has no
file identity, so only the open handle's type and size are rechecked.
On any other target (the BSDs, illumos and Linux on other architectures,
riscv32, mips and sparc among them) the file is opened with no flags: there
a FIFO
swapped in after the check blocks the open for ever. A link swapped in is
still refused on Unix by the device and inode check.
One existence probe is also left: a link that leaves the package and
comes back (`/probe/dir/../../<package root>/file`) resolves, and is read,
only if `/probe/dir` exists, so a package can learn whether a directory
exists, though not what any file holds. A hard link inside the package
to a file outside passes every check (it *is* a file inside). Both close
with the same root-relative resolution as the directory swap.
The package directory itself may be a link: "inside the package" means
inside wherever it resolves, which can only expose the fixed names
`mosaic-package.toml`, `src/<Name>.mil` and `src/<Name>.mll`.

```rust
use mosaic_package_resolver::{LayoutPackageResolver, ResolveBudget};

let resolver = LayoutPackageResolver::new(search_paths)
    .with_budget(ResolveBudget { max_depth: 32, ..ResolveBudget::DEFAULT });
```

Why 64: the composed tree is handed to the backends, which recurse over
it. On a 1 MB stack (the Windows main thread, debug build):
- the HTML emitter overflowed between depth 96 and 128;
- the resolver now spends about 1.2 KB per level.

`mosaic-emit-html`'s `tests/resolver_depth_contract.rs` emits a tree at
exactly `DEFAULT.max_depth` on a 1 MB thread, so a default that outgrows a
backend fails there. Each backend's own bound is tracked in #22326.

`tests/budget.rs` checks each limit:
- at its exact boundary (`max` passes, `max + 1` fails), forwarding and
  the mount chain included;
- against the issue's chain and diamond, and the review's forwarding
  chains (deep and wide), alias chain and over-wide layout;
- on a 1 MB thread;
- with 400 random package graphs and budgets, forwarding included,
  checked against an independent model that expands the tree literally.

`tests/bytes.rs` checks the byte charge at its exact boundaries, measured
from the output by an independent count, the review's exponential and
fan-out shapes on a 1 MB thread, and the expression-nesting cap with
brackets and prefix operators.

`tests/file_limits.rs` checks the file bounds at their exact boundaries
and a FIFO source. `tests/contained_reads.rs` checks each link, FIFO and
limit refusal in `build()` and on the resolve path, each beside a control
that still works; `tests/read_races.rs` runs the two swap races. Mutants of every check are killed (see the CHANGELOG).
A component nested inside itself through children is still refused as a
cycle, though it is finite (#22348).

## Kernel set

The kernel is frozen per UI29 §2.4.  This crate hard-codes it as
`KERNEL_PRIMITIVES`.  UI29 §2.1 lists 15 primitives; we also include
`Else` here because the `moslayout-compiler` tokenizes it as its own tag
even though UI29 treats it as a continuation of `If`.  See the comment on
the constant in `src/lib.rs` for details.

## Relationship to other crates

- **mosaic-package-manifest** (UI29-R1): the resolver depends on it to
  parse each dependency's `mosaic-package.toml`.
- **mosaic-compile** (future): will call `build()` once per user package
  and consult `resolve()` on every tag encountered by the moslayout AST
  walker.
- **mosaic-emit-react / -swiftui / -qt / …**: never see the resolver
  directly; they only see lowered kernel primitives or pre-compiled
  component references the resolver mediated.
