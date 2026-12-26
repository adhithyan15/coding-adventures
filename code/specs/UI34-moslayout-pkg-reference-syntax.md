# UI34 — `pkg::package-name::Component` reference syntax for moslayout

**Status:** Specification (draft)
**Layer:** moslayout language (`.mll` grammar, AST, compiler resolver)
**Depends on:** UI14 (moslayout), UI28-1 (`mosaic-pkg-grid` userland
package), UI29 (kernel primitives), UI33 (rewrite-unified-architecture).
**Unblocks:** removing every hand-written Grid widget from the VisiCalc
demos by letting each demo's `.mll` import the canonical Grid composition
from `mosaic-pkg-grid` instead of inlining it.

---

## 1. Motivation

UI28-1 ships `mosaic-pkg-grid` v0.2.0 as the canonical userland Grid.
The package exports `Grid`, `Cell`, and `Column` built from UI29 kernel
primitives — exactly the composition every backend's emitter already
lowers.  The package compiles clean, has integration tests, and is the
single source of truth for what a Grid is.

In spite of that, every VisiCalc demo today either:

1. Inlines a hand-copied version of `mosaic-pkg-grid`'s Grid layout
   into its own `.mll` file (the React demo) — drifting the moment the
   package changes; or
2. Hand-writes the grid widget directly in the host language
   (`Grid.swift`, `Grid.kt`, `grid.dart`, `<table>` literals in
   `index.html`, inline `QtQuick` in `main.qml`) — duplicating the
   composition N times with no consistency guarantees.

The leading comment of `code/programs/mosaic/visicalc/Grid.desktop.mll`
documents the missing piece in plain English:

> The VisiCalc demo cannot yet `import` Grid from that package
> cross-repo because mosaic-compile's package-resolver isn't wired
> through the demo's build script — so the composition is inlined here.
> When the package-resolver lands, this whole file collapses to:
>
>     layout Grid {
>       pkg::mosaic-pkg-grid::Grid (
>         viewport-rows:  slot: viewport-rows ,
>         column-headers: slot: column-headers ,
>         …
>       )
>     }

UI34 specifies the `pkg::…::…` syntax referenced there — the grammar
extension, the AST shape, the resolver semantics, and the per-backend
contract — without yet committing to any one backend's implementation.

---

## 2. Surface syntax

A layout node tag may take one of two forms:

```
node = qualified_name [ part_name ] [ "(" prop_list ")" ] [ "{" node* "}" ]
qualified_name = NAME
               | "pkg" "::" NAME "::" NAME
```

The unqualified form (just `NAME`) is unchanged from UI14 — it names
either a kernel primitive (`Box`, `HostTable`, …) or a same-file local
component reference.

The qualified form **`pkg::P::C`** names component `C` exported by
package `P`.  `P` is the package's `name` field in `mosaic-package.toml`
(kebab-case, e.g. `mosaic-pkg-grid`, at most 214 bytes: see §5.1.1).  `C` is one of the entries in
`[components].exports` (PascalCase, e.g. `Grid`).

### 2.1 Example

```mll
layout Sheet {
  Column [ root ] {
    pkg::mosaic-pkg-grid::Grid (
      viewport-rows:  slot: viewport-rows ,
      column-headers: slot: column-headers ,
      column-widths:  slot: column-widths ,
      selected-row:   slot: selected-row ,
      selected-col:   slot: selected-col ,
      edit-row:       slot: edit-row ,
      edit-col:       slot: edit-col ,
      edit-content:   slot: edit-content ,
      onNavigate:     emit: onNavigate ,
      onEditCommit:   emit: onEditCommit ,
      onEditCancel:   emit: onEditCancel
    )
  }
}
```

### 2.2 What `pkg::` deliberately does NOT do

- **No version specifier.**  Package versions live in
  `mosaic-package.toml`'s `[dependencies]` table, not inline in the
  reference.  This matches how every other ecosystem (Cargo, npm,
  Maven) keeps source code free of versions.
- **No path / module subscripts.**  A package's exports are flat
  (UI28-1 §3): every export is named once in `[components].exports`
  and is reachable via `pkg::P::Name`.  Three-level paths like
  `pkg::P::layout::Grid` are deliberately not part of the grammar.
- **No `pkg::self::…` form.**  Within a package's own source files,
  the unqualified form `Grid` already resolves to the sibling
  component (this is what the XAML registry calls *self-reference*).
  Adding `pkg::self::Grid` would be redundant.

---

## 3. Grammar changes

### 3.1 `moslayout.tokens`

Add one literal token and one keyword:

```
DOUBLE_COLON = "::"   # listed BEFORE COLON for maximal munch

keywords:
  layout
  slot
  emit
  pkg            # new — fourth structural keyword
```

The `pkg` keyword is unambiguous in expression position because
expressions never start a node, and unambiguous in node position
because nodes never start with `slot` / `emit` either.  Authors who
were previously using `pkg` as a slot or part name (none, as far as
the repo audit shows) would need to rename; the grammar test suite
should fail loudly if any in-repo `.mll` regresses.

### 3.2 `moslayout.grammar`

```
node            = qualified_name [ part_name ] [ LPAREN prop_list RPAREN ]
                                              [ LBRACE { node } RBRACE ] ;
qualified_name  = NAME
                | PKG DOUBLE_COLON NAME DOUBLE_COLON NAME ;
```

`PKG` is the new keyword token from §3.1.  The rule is LL(1): the
parser knows from the first token whether to take the unqualified
or qualified branch.

The two NAMEs in the qualified branch are validated by the compiler,
not the grammar — kebab-case package name first, PascalCase
component name second.

---

## 4. AST changes

### 4.1 `LayoutNode` — encoded-tag form

`LayoutNode` is **unchanged**.  Qualified references are stored
inside the existing `tag: String` field, encoded with the same
`pkg::P::C` shape the source language uses:

```rust
pub struct LayoutNode {
    /// Either an unqualified component name (`"Grid"`, `"HostTable"`)
    /// or a qualified reference (`"pkg::mosaic-pkg-grid::Grid"`).
    pub tag: String,
    pub part_name: Option<String>,
    pub props: Vec<LayoutProp>,
    pub children: Vec<LayoutNode>,
}
```

Two small helper methods expose the structure without forcing
callers to split the string:

```rust
impl LayoutNode {
    /// `Some((package, component))` for qualified tags.
    /// `None` for unqualified references.
    pub fn package_ref(&self) -> Option<(&str, &str)>;
    /// The unqualified component name — strips the `pkg::P::`
    /// prefix when present.
    pub fn component(&self) -> &str;
}
```

This is a deliberate revision of the earlier draft that proposed a
new `package: Option<String>` struct field.  The encoded-tag form
wins on:

- **Source compatibility.**  ≈ 350 in-repo `LayoutNode { … }` literal
  constructions in test code keep compiling unchanged.  A new struct
  field would require touching every one of them.
- **Wire compatibility.**  The serde JSON shape that downstream
  tooling (`mosaic-driver`, language-server, debugger) consumes is
  byte-identical for every existing layout.
- **Zero cost when unused.**  The unqualified path stays a single
  string comparison; `package_ref()` returns `None` after one
  `starts_with("pkg::")` check.
- **Round-trip is exact.**  Re-emitting the AST yields the same
  source text the author wrote.

The struct-field form (the earlier draft) is preserved as a
follow-up amendment if downstream tooling ever wants cheap
field-projected access to the package name.

### 4.2 `analyze()` and `validate()`

`analyze()` writes the qualified reference into `tag` using the
canonical `pkg::P::C` form.  Unqualified nodes are unchanged.
`validate()` gains two new checks:

- **PK1** — qualified tag's package name must be kebab-case
  (`[a-z][a-z0-9]*(-[a-z][a-z0-9]*)*`).  This is the same shape
  `mosaic-package-manifest` already enforces on `package.name`.
- **PK2** — qualified tag's component name must be PascalCase.

Cross-package resolution (does the package exist? does it export
this component?) is a *resolver-layer* concern, not a validator one;
see §5.

---

## 5. Resolution semantics

Resolution happens in **`mosaic-compile`**, not in the per-backend
emitter.  The emitter sees only kernel primitives and resolved local
components; it never sees a `pkg::` reference.

This is a deliberate choice — Path A in the design space — for three
reasons:

1. **Universal across backends.**  Every backend benefits from the
   same one resolver implementation.  No per-emitter package code
   path, no per-emitter import vocabulary.
2. **No package-publish prerequisite.**  Packages ship `.mil`/`.mll`/
   `.msl` source; the resolver compiles them in-context.  We avoid
   the npm-style per-target pre-compilation step for now.
3. **Preserves the kernel-primitive moratorium.**  The set of tags
   any emitter must handle is exactly the UI29 kernel.

The XAML registry (Path B — import-and-call) stays available for
backends with first-class component-reference systems (XAML's xmlns,
future React's `import` statement); UI34 does not deprecate it.
Backends are free to opt into Path B in a later spec if their target
ecosystem makes it cheaper.

### 5.1 Resolution algorithm

Inputs to `mosaic-compile`:

- The consumer's `--interface` / `--layout` / `--style` triple.
- `--package-manifest <path>` (already exists) — optional, points at
  the consumer's *own* `mosaic-package.toml`.
- A new optional `--package-search-path <colon-separated-list>` —
  directories to search for sibling packages by name.  Defaults to
  the consumer's own package directory plus a small set of well-known
  workspace roots (`code/packages/`).

Algorithm — invoked once per `pkg::P::C` reference found while
analyzing the consumer's `.mll`:

1. Locate package `P` by searching `--package-search-path` for a
   directory containing a `mosaic-package.toml` whose
   `package.name == P`.  Error `PackageNotFound { package: P }` if no
   match.
2. Read the manifest; assert `C ∈ [components].exports`.  Error
   `ComponentNotExported { package: P, component: C }` otherwise.
3. Locate the three component source files relative to the package
   root (`src/C.mil`, `src/C.mll`, `src/C.dark.msl` — UI28-1 §3.1
   layout).  Compile them through the same `mosmodel_compiler` /
   `moslayout_compiler` / `mosstyle_compiler` pipeline the consumer
   uses.
4. **Inline** the resolved `LayoutDef.root` into the consumer's tree
   at the `pkg::P::C` reference site.  Inlining rules:
   - Props passed at the call site (`viewport-rows: slot: x`) bind to
     the called component's same-named slots — this is how the
     existing same-file component-reference path already works
     (UI14 §6).
   - **Required slots.** Before substitution, the callee's interface
     is checked: every slot with no default must be bound at the call
     site, or the result is `SlotBindingMissing` (§7). An omitted slot
     with a default takes its default.
   - **Part names.** *As built:* the called component's part names
     are inlined **as authored** (`sheet` stays `sheet`), so the
     consumer, its tests, and every backend's accessibility id,
     test tag or object name see the package's own names. The
     `<P>__<C>__` prefix this section first proposed was never
     implemented. A part name written at the call site replaces the
     component root's.
   - **Mounting a component more than once.** The resolver counts
     mounts per `(P, C)` across the whole resolved tree, including
     mounts nested inside other packages. The **first** mount keeps
     its authored names, so single-mount output is unchanged. The
     n-th mount (n ≥ 2) gets every inlined part name suffixed `-m<n>`
     (`empty-state` → `empty-state-m2`, `empty-state-title-m2`). It
     is `-m2`, not `-2`, because a Mosaic identifier segment cannot
     start with a digit, and a consumer `.msl` must be able to name
     the part.
     Excluded from the suffix: a root name the caller wrote, and
     children the caller splices in, which are the caller's own
     parts. The artifact builder gives each renamed part a copy of
     the original part's style, all states included, so the n-th
     mount renders like the first. A consumer `.msl` may style
     `empty-state-m2` directly, and that style replaces the copy. A
     suffixed name that clashes with a real part is still a
     `DuplicatePart` error. Before this, a second mount always failed
     with `DuplicatePart` (Trestle's Checklists view had to fall back
     to plain text, task-app-checklists-view-v1.md).
   - The called component's slot-binding sites that reference
     SlotRefs use the consumer's slot names directly — the resolver
     has already substituted them at step 4.1.
5. Recurse — the resolved subtree may itself contain `pkg::` nodes
   (e.g. `mosaic-pkg-grid::Grid` references `mosaic-pkg-grid::Cell`).
   The resolver tracks the in-flight set of `(P, C)` pairs and
   errors on a cycle as `CircularPackageReference`.

The resolver is purely additive — when `--package-search-path` is
not set and no `pkg::` references are present, the compile path is
unchanged from today.

### 5.1.1 Composition budget (#22272)

The parser caps each file's nesting, but inlining composes files. A
dependency made of individually legal files could compose without bound:

- 201 tiny components, each nesting 40 `Column`s and mounting the next,
  compose to about 8,040 levels and overflowed the compiler's stack;
- a chain of n components that each mount the next twice produces
  2^(n+1) − 1 nodes. 21 files of 60 bytes produced two million nodes,
  and n ≈ 30 exhausted memory.

So one resolution, both the required-binding walk and the inlining walk,
spends a single `ResolveBudget`:

| limit            | default | measured need (2026-12-21)          |
|------------------|---------|-------------------------------------|
| `max_depth`      | 64      | 20 (TaskApp, the deepest real app)  |
| `max_nodes`      | 100,000 | 435 (TaskApp, the largest)          |
| `max_components` | 1,024   | under 30 distinct components        |
| `max_bytes`      | 8 MiB   | 22 KB (EngramApp, the largest)      |
| `max_read_bytes` | 16 MiB  | 544 KB (every `.mil`, `.mll` and manifest in the repository, 2026-12-22) |

- **Depth** is the depth of the composed output tree (root = 1). A mounted
  component's root takes its call site's depth. Every walk checks depth
  *before* it recurses.
- **Depth also bounds the mount chain**: the components inlined one inside
  another. A component need not add depth: an alias (`layout A { B }`)
  adds none, and content a component forwards to another as its children
  lands below the node they share. Without this rule a chain of 1,000
  aliases is one node deep, and a walk still recurses 1,000 times. With it,
  a walk's stack is bounded by `max_depth` levels plus `max_depth` links,
  whatever the input.
- **A substitution is measured before it is built.** When a component's
  root is itself a call site, every link of the chain is inlined at the
  same output node, carrying everything built so far into the next as
  children. Charging that node once let a chain of 60 forwarding
  components carry 2,400 levels before any check saw them. Each
  substitution now computes the height and node count of what it is about
  to splice (the callee's folded layout plus the children it carries) and
  is refused if that cannot fit. The figures are lower bounds on the
  finished subtree, because inlining never replaces a node with fewer than
  one, so the refusal is the one the walk would reach later. The limit protects the consumers of the resolved tree
  too, so it is sized for the hungriest measured one. Measured in an
  unoptimised build on a 1 MB stack (the Windows main-thread default),
  where frames are largest:
  - the resolver costs about 1.2 KB per level;
  - `mosaic-emit-html` costs about 8–10 KB per level and overflowed
    between 96 and 128 levels.
  64 fits both with room to spare. Each crate has a test that runs the
  default depth on a 1 MB thread. The other emitters are not yet measured.
- **Nodes** counts the output tree as it is produced, so an exponential
  composition is refused after `max_nodes` steps. The work done is
  O(`max_nodes` × largest component), not O(2^n).
- **Components** counts distinct `(package, component)` pairs, each
  counted when it is first *asked for*, before it is loaded, so a layout
  naming thousands of missing components cannot buy thousands of package
  scans. Loading a component also loads the interface of every component
  its layout mounts. A layout that mounts more distinct components than
  `max_components` is refused as it is loaded, before any of them is read.
  Once a component has loaded, its mounts are counted at once rather than
  when the walk reaches them, so interface loads stay within twice
  `max_components`.
- **Reads** (`max_read_bytes`, #22377) counts the bytes of package files
  one resolver reads: manifests, `.mil` and `.mll` files. Each file is
  read and compiled at most once per resolver. A component's `.mil` used
  to be compiled twice, once for its interface and again when it was
  loaded. Each file is capped (`MAX_SOURCE_BYTES`, 1 MiB;
  `MAX_MANIFEST_BYTES`, 256 KiB), but nothing capped the total, and
  compiling costs about 1.2 s per MiB in a release build (4.6 s in
  debug). So 1,024 components of 1 MiB each could take about 2.6 hours
  of debug compile time. A file is charged once it is read and before it
  is compiled: a read that takes the total past the limit is refused
  with `BudgetExceeded { limit: Reads }`, and nothing past it is
  compiled. The default is 16 MiB, about 30 times every Mosaic source in
  the repository, or about 20 s of release compile time at worst. The
  total is per resolver, not per resolution: a file read for one
  resolution is not read again for the next.
- **Bytes** (`max_bytes`, #22352) counts the text substitution writes.
  A node's text is its tag, its part name, and every prop's name and
  value. A number counts as the length it prints: emitters write it with
  Rust's `Display`, which prints an `f64` in full decimal, so `1e308`
  prints as 309 digits and the smallest subnormal as 326 characters
  (#22377). Counting every number as 8 bytes let what emitters write
  pass `max_bytes` by about 40×. Each mount writes a copy of the
  callee's layout and then grows it by binding: a `slot:` reader takes the
  bound value, and an expression takes the bound value's text at every
  occurrence. Without this limit, a chain of seven components, each
  reading its slot ten times in one expression, built 152 MB (2.9 GB of
  memory) in a tree of seven nodes. The tree budget never saw it.
  - A mount is charged the callee's size before the copy is made, then the
    size of the copy once the caller's part name and any hygiene renames
    are applied, then each binding's growth before the grown value is
    built. Nothing past the limit is allocated.
  - The consumer's own layout is not charged, only what mounts write. The
    charge is what a mount writes, not what survives: branches that
    constant folding later drops are charged too, and a component mounted
    twice is charged twice.
  - This bounds the copying half of #22353 (each mount paying for its
    whole callee); the per-mount export lookups are fixed separately.
- **Expression nesting.** Substitution wraps an expression bound into
  another as `( … )`, and each link may add prefix `!` operators, so a
  chain of links nests deeper at every link while staying small. Backends
  re-parse expressions recursively: the XAML lowering overflows a 1 MB
  stack between 800 and 1,600 levels. An expression's nesting is its open
  brackets plus the prefix operators still waiting for their operand,
  outside string literals; `slot:` in `slot: x` is part of the operand.
  An expression that substitution makes deeper may nest at most
  `max(max_depth, its authored nesting)` levels; past that it is refused
  as a depth failure. An expression a file writes itself is never refused
  for its own nesting, which the parser bounds.
- **What a package's files may cost.** Each manifest is read and parsed
  once per resolver, not once per mount. A manifest over 256 KiB, a source
  over 1 MiB, or anything that is not a regular file (a FIFO would block
  the read) is refused unread. The largest real ones are 2.6 KB and 40 KB.
  Its export list is turned into a set once per resolver too (#22353):
  checking whether a tag is an export is a lookup, not a copy and a scan
  of up to ~20,000 names at every mount and every node.
- **What looking a package up may cost (#22355).** The search path is
  read once per resolver, on the first lookup, into a name → directory
  index: each root is listed, each manifest parsed once, and the first
  directory to declare a name in search-path order owns it. Every lookup
  after that, a miss included, is a hash lookup. Before, each miss
  rescanned the path, so a manifest declaring 15,000 missing dependencies
  cost 15,000 scans (34 s with 1,000 packages on the path). One
  resolver therefore sees one consistent set of packages; a package added
  during its lifetime is seen by the next resolver.
  - A file swapped between its check and its open (CWE-367, #22496):
    `read_bounded` checks the path with `lstat`, opens it, and checks the
    open handle again (a regular file within the limit and, on Unix, the
    same device and inode). Where the platform's `open(2)` flag values are
    known, the open also passes `O_NOFOLLOW | O_NONBLOCK | O_NOCTTY`, so a
    swapped-in link fails to open and a swapped-in FIFO cannot block it.
    std does not name these flags and the crate takes no `libc`
    dependency, so they are written out in one table, keyed by
    `target_os` and `target_arch`, that also generates the `cfg` arms:
    - Linux: x86_64, x86, aarch64, arm, riscv64, powerpc, powerpc64,
      s390x, loongarch64;
    - Android: x86_64, x86, aarch64, arm, riscv64;
    - macOS, iOS, tvOS, watchOS, visionOS.

    A value is listed only if its definition was read; every other target
    opens with no flags, never with a guess. There a swapped-in FIFO blocks
    the open (a denial of service); a swapped-in link is still refused on
    Unix by the device and inode check. A test on any host pins every
    target's numbers; only the host's own are tried against a kernel.
  - Not closed (INFO): a *directory* above the file swapped for a link
    between the check and the open (#22769). Static package files are not
    affected.
- **What the required-binding walk may cost (#22372).** The walk visits
  the consumer's layout and, once each, the layout of every component it
  reaches, so its visits are linear in what it has read. The total read
  has no cap of its own yet (#22377). What had no bound was the work at
  each call site. It scanned every slot of its callee and built a complete
  `SlotBindingMissing` (with the whole call-site path joined) for every
  missing slot, and discarded the error only afterwards, if the report was
  full. A component with 38,000 required slots, mounted 5,000 times with
  none bound, built 190 million errors in 67 s.

  Now:
  - A loaded component keeps the names of its required slots as a set
    (the child-mount slot excluded). A call site counts how many of its
    props name one, so finding how many are missing costs O(props), not
    O(slots).
  - An error is built only while the report has room
    (`MAX_REPORTED_ERRORS`). A call site builds at most that many errors,
    taking the missing slots in declaration order. It joins its path at
    most once. Every miss past the cap is only counted, in `omitted`. The
    same goes for `UndeclaredPackageReference`, which is not built past
    the cap either.
  - The report is unchanged: the same errors, in the same order, with the
    same `omitted` count.
  - Visits do not spend `max_nodes`. A forwarding component (`layout A { B }`)
    is two visits but one output node, so a visit count held to
    `max_nodes` would refuse output that fits.

- **What a package's name may cost (#22373).** Inlining writes the
  package name into the tree, and into its own records, once per local
  reference and once per renamed part:
  - `qualify_local_refs` turns each unqualified reference `C` to one of
    the package's own exports into `pkg::P::C`.
  - A second or later mount suffixes every part name with `-mN` and
    records a `PartRename` holding the package and component names.

  Before, none of this was charged, and nothing bounded the name: the
  manifest parser accepted a kebab-case name of 50,000 characters. A
  consumer that wrote only a short package's name could still reach a
  long one through it. 30,000 local references in a package with a
  60,000-character name used 1.9 GB of memory in 52 s, while only 60 KB
  was charged.

  Now:
  - `mosaic-package-manifest` refuses a `[package].name` or a
    `[dependencies]` key longer than `MAX_PACKAGE_NAME_BYTES` (214, npm's
    limit) as `InvalidPackageName`. The longest real name is 54 bytes.
    A package with a longer name is refused when the search path is read,
    so it is never found.
  - Component names are already bounded. A component is read from
    `src/<C>.mil`, and a file name longer than 255 bytes cannot exist.
  - Each mount charges the qualified tags and the `-mN` suffixes to
    `max_bytes` *before* writing them: (`pkg::` + `P` + `::`) per local
    reference, and the suffix per renamed part. It counts them first and
    is refused if they do not fit, as binding is.
  - `PartRename` records are not charged. Each one copies a part name
    already charged in the tree, plus a package name of at most 214 bytes
    and a component name of at most 255, so they are bounded by
    `max_nodes` × 469 bytes plus twice `max_bytes`.

- **What a mount may cost besides its text (#22374).** Each mount is
  charged its callee's layout, but it also did work in proportion to the
  callee's *interface*, which the layout need not mention at all:
  - it copied every default binding;
  - it matched each call-site prop against the whole slot list;
  - it walked every slot looking for `one-of` values.

  The scope check and the hygiene rename did the same: they copied a
  mounted component's slot list out of the interface cache, and scanned
  it for every bare word at a call site. A component with 38,000
  defaulted slots and a one-node layout, mounted 99,000 times, took 505 s.

  Now each component's interface is read once into a shared record: its
  slots, plus each `one-of` slot's values as a set. A loaded component
  also keeps:
  - the set of names a call site may bind (its slots and emits);
  - its defaults, kept only for the names its layout mentions. Binding
    looks up nothing else, so the bindings are the same.

  A mount then costs O(its call-site props + the defaults its layout
  reads), and the latter is bounded by the layout, which bytes already
  charge. `one-of` literals come from the call-site props alone; a
  `one-of` slot cannot have a default. Checking whether a bare word is a
  `one-of` value is a lookup.

Exceeding a limit stops resolution with `BudgetExceeded`, which names the
limit, its value and the mount chain that reached it. The error is fatal
and is not collected into `Multiple`: work past the limit is exactly what
the budget exists to prevent. A caller that needs more (a generated layout
it trusts) passes a larger budget with
`LayoutPackageResolver::with_budget`. There is no unlimited setting.

### 5.2 Cache & build-graph integration

Each resolved package compilation is keyed by
`(package-root-absolute-path, package-version, component-name)` and
the result is memoised inside a single `mosaic-compile` invocation.
The build-tool (Go implementation at `code/programs/go/build-tool/`)
already tracks file modifications; resolved packages register as
input dependencies of the consuming component so a touch on
`mosaic-pkg-grid/src/Grid.mll` invalidates every consumer.

---

## 6. Per-backend contract

Emitters need **zero** new code paths to support UI34.  By the time
the resolver hands them a `LayoutNode` tree:

- Every `pkg::` reference has been substituted with the resolved
  subtree.
- Every remaining `tag` is either a kernel primitive (UI29) or a
  same-file local component (UI14 §6 — unchanged path).
- No `tag` starts with `pkg::` after resolution
  (`debug_assert!(!node.tag.starts_with("pkg::"))`).

A diagnostic-only check (`debug_assert!`) in each emitter's entry
point can confirm this invariant during development; release builds
omit the check.

### 6.1 What the backends actually do — measured (#14886)

The `debug_assert!` above was never added to any emitter. That turned out
not to matter, because the real behaviour is stronger than the assert would
have been: an assert vanishes in release builds, whereas every backend
already refuses a qualified tag with a clean, named error.

Measured by handing each backend a layout containing
`pkg::mosaic-pkg-grid::Cell` with **no resolver pass**, with a bare unknown
`Cell` as the control so “rejects qualified tags” could be told apart from
“rejects unknown tags”:

| backend | qualified tag | bare unknown tag |
| --- | --- | --- |
| compose, html, react, swiftui, qt, webcomponent | `UnknownPrimitive("pkg::mosaic-pkg-grid::Cell")` | `UnknownPrimitive("Cell")` |
| xaml | resolves it — see 6.2 | `UnknownComponent("Cell")` |
| **flutter** | `UnknownPrimitive(..)` | **`Ok`** — see 6.3 |

No backend silently drops the qualifier and resolves the tag structurally,
which was the failure mode worth checking for: it would produce a component
reference to the right *name* from the wrong *package*.

### 6.2 XAML resolves a qualified tag, by design (#14884)

§6 says no `tag` starts with `pkg::` after resolution. That holds for a
full build, but XAML has a second, resolver-less entry point that §6 did not
anticipate: `from_pipeline` called directly with a `ComponentRegistry`, which
is how `mosaic-compile --package-manifest` compiles a single component and
how `tests/pkg_grid_compiles_to_xaml.rs` exercises the registry.

On that path a qualified tag does reach the emitter. `emit_component_reference`
splits it with `LayoutNode::package_ref()` and uses the component half for
both the registry key (the registry is keyed by bare export names) and the
emitted element name — `<grid:pkg::mosaic-pkg-grid::Cell/>` is not
well-formed XML. A tag that names a package explicitly must match the
registration's package, so `pkg::other-pkg::Cell` does not resolve to
`mosaic-pkg-grid`'s `Cell`.

This is narrower than the “Path B” below: it is not a `--keep-pkg-refs`
mode, just the registry path being made correct for input it can genuinely
receive.

### 6.3 Flutter does not fail closed

Flutter is the one backend that returns `Ok` for an unresolved component
reference, emitting a comment and a zero-size widget:

```dart
/* TODO: component reference 'Cell' not yet resolved */ const SizedBox.shrink()
```

Every gate downstream of `from_pipeline` then passes: the build is green and
the component is absent. This is how `mosaic-pkg-grid` appeared to work on
Flutter while six backends refused it — Flutter was not the one that
supported the package, it was the one that could not report the failure.
Tracked in #14892.

Backends that *want* to render a `pkg::` reference as a real
component-system call site (XAML `<grid:Grid>`, future React
`import` + `<Grid />`) can opt into a Path B emit by reading the
unresolved-tree representation through a new `mosaic-compile`
flag (`--keep-pkg-refs`).  UI34 does not specify that path; it is
left for a future amendment.

---

## 7. Error model

The resolver surfaces precise, fixable errors:

| Variant | Meaning | Suggested fix |
|---|---|---|
| `PackageNotFound { package }` | No `mosaic-package.toml` matched | Add the package directory to `--package-search-path` or check the kebab-case name. |
| `ComponentNotExported { package, component, available, exported }` | Manifest's `[components].exports` does not list the component. `available` holds at most 8 exports, each cut to 128 bytes; `exported` is how many there are | Add the component to the manifest, or re-check the PascalCase name. |
| `ComponentSourceMissing { package, component, file }` | `src/<C>.mil` (or `.mll`/`.msl`) is missing | Add the missing file to the package. |
| `CircularPackageReference { cycle }` | `pkg::A::X → pkg::B::Y → pkg::A::X` | Refactor the cycle out; package graphs must be DAGs. |
| `BudgetExceeded(BudgetExceeded { limit, max, mount_chain })` | The composed tree passed `max_depth` levels, `max_nodes` nodes, `max_components` components or `max_bytes` bytes, or substitution nested an expression too deeply (§5.1.1) | Find the component in `mount_chain` that nests or repeats without bound. If the layout is trusted and really this large, raise the limit with `with_budget`. |
| `SlotBindingMissing { package, component, slot }` | Call site did not supply a required slot | Bind the slot at the call site, or give it a default in the component's `.mil` (`slot x : text = "" ;`). |
| `UndeclaredPackageReference { consumer, package, component, call_site, manifest_path, found_version }` | `pkg::P::C` names a package that is neither the referencing package nor in its `mosaic-package.toml` `[dependencies]` | Add `P = "<version>"` to `[dependencies]` in the named manifest (mosaic-package-publishing-v1 §10 Phase 1b). |

Each error carries the source span of the offending `pkg::` reference
so editors and language-server clients can underline it.

**An error is bounded and safe to print (#22354).** Errors are built
from what a package supplies, which is untrusted:

- **Bounded (CWE-770).** No error holds more than a bounded amount of a
  package's text: `ComponentNotExported` lists a few names and a count,
  not the whole export list. Compiler output, manifest and requirement
  errors and I/O details are cut to 4 KiB (`MAX_ERROR_DETAIL_BYTES`) when
  the error is built, ending `… (N bytes omitted)`.
- **Names and call sites are bounded too (#22376).** The cap above
  covered `detail` only. A call-site path is as long as the tree is deep
  times its segments, and a name in a tag (`pkg::<P>::<C>`) is as long as
  the source allows. One `Multiple` error from 100 call sites under a
  720 KB path printed 72 MB. So:
  - every name an error holds (package, component, consumer, slot,
    identifier, and each entry of a cycle or a mount chain) is at most
    128 bytes (`MAX_ERROR_NAME_BYTES`). A longer one keeps its first 96
    bytes and ends `… (N bytes)`. This is applied when an error is
    recorded, and again to every error a resolution returns;
  - a call site is built from its path's last 8 segments
    (`MAX_CALL_SITE_SEGMENTS`), each cut the same way, after
    `… N more >` when segments were left out. The whole path is never
    joined.

  So one error is at most a few KiB and a `Multiple` at most a few
  hundred, whatever the package. The count of errors left out saturates
  rather than wraps.
- **Escaped (CWE-150).** Every path, detail and quoted expression is
  printed with control characters and Unicode bidi formatting characters
  written as `\u{…}`. A directory named `x<ESC>[2J<LF>FAKE` cannot clear
  a terminal or forge a log line, and a reader still sees the characters
  it holds.

**Implementation note: `SlotBindingMissing` (2026-10-26,
mosaic-unbound-slot-semantics-v1 §4 R1 / follow-up F1).** Built in
`mosaic-package-resolver` as
`SlotBindingMissing { consumer, package, component, slot, call_site, defaultable }`.
How it behaves:

- **When it runs.** Once per resolve, before any substitution. It walks the
  consumer's tree and, once each, the layout of every package component it
  reaches. A nested reference inside a package is reported against that
  package component, and an unqualified reference to a sibling export
  counts as a call site. Caller-authored children belong to the component
  that wrote them.
- **What it checks.** The callee's *interface*: every slot in its `.mil`
  with no default. It does not look at which slots the layout reads, so a
  required slot the layout never uses must still be bound. That is what
  stops an unbound name surviving into the consumer's scope, where it was
  captured by a same-named consumer slot or leaked into an expression as an
  undeclared identifier.
- **The one exemption.** The slot that the layout's `slot: <name>` child
  mount names is filled by the caller's children, not by a prop, and an
  unfilled mount is removed (UI29-2). Every other `node` or `list<node>`
  slot is read as a prop (`HostSurface ( content: slot: x )`), which
  children cannot fill, so it is required like any other slot.
- **Callee scope.** When a package component is loaded, two more names are
  checked, because substitution cannot rewrite them and they would
  otherwise be resolved in the consumer's scope:
  - Every free name in its expressions must be a declared slot (kebab-case
    or camelCase), a `For` `as:`/`index:` binding in scope, or
    `true`/`false`. Names after `.` and string contents are not free.
    Anything else is `UndeclaredExpressionIdentifier { package, component,
    identifier, expression }`.
  - A bare NAME prop value (`content: title`) is a `Keyword` in the IR, but
    the emitters lower it to a variable in most positions: React writes
    `{title}`, HTML writes `{{title}}`. It is treated like a bare name in an
    expression, except when it is a literal:
    - `true` or `false`, anywhere;
    - a position in `moslayout_compiler::KEYWORD_LITERAL_PROPS`, the
      kernel's enum props (`a11y-role`, `axis`, `collapse`, `kind`, `dir`,
      `target`, `table-cell-role`);
    - a `For`'s `as:`/`index:`;
    - at a call site, a value bound to a `one-of` slot of the component it
      mounts, but only if it is one of that slot's declared values. Any
      other bare NAME there is an identifier. `tone: tone` forwards the
      caller's own `tone`, and `tone: authToken` is
      `UndeclaredExpressionIdentifier`. If a declared value is also the
      name of one of the caller's slots or loop bindings, the declared
      value wins.
    A bare NAME that names one of the component's own slots is rewritten to
    `slot: <name>`, so it takes the call site's binding or the default.
    Before, it showed the consumer's slot of the same name.
    The layout validator applies the same rule to every layout compiled
    with its interface, packages and applications alike (UI29 §3.4, "A
    bare name must be bound"), so outside call sites an unbound bare
    NAME in a package now fails as the layout compile error
    `UnboundName` (wrapped in `NestedCompileError`) before this check
    runs; the check remains for call-site values, which need the
    mounted component's interface.
  - The mount slot may be read only by the mount. A read anywhere else,
    whether as a prop, as a bare NAME, or inside an expression, is
    `ChildMountSlotReferenced { package, component, slot }`.
- **`one-of` values are strings in the callee.** A call-site value that is
  one of a `one-of` slot's declared values (`tone: loud`) is substituted as
  the string `"loud"`. A `KEYWORD_LITERAL_PROPS` position is the
  exception: there it is substituted as the bare enum value. It never
  becomes an identifier. Before, `content: slot: tone` showed React
  `{loud}`, and `( tone == "calm" )` became `( loud == "calm" )`, an
  undeclared identifier (unbound-slot-semantics-v1 P14).
  - After substitution, expressions that have become constant are
    evaluated, because TypeScript rejects a comparison between two
    different string literals (TS2367). This covers `==`/`!=` on two
    literals of one kind, numeric `<`/`<=`/`>`/`>=`, `!` of a boolean, and
    `&&`/`||` with a boolean literal on the left.
- **Bindings.** Only call-site props that name a declared slot or emit
  become bindings. Inside a `For`, a bare name that matches the loop's
  binding is the loop variable and is not rewritten (UI29 §3.4, "For
  wins"). Reporting a call-site prop that names nothing is F2
  (`UnknownSlotBinding`).
- **Every error.** Every missing slot at every call site is reported in one
  `Multiple` error, up to 100 of them, followed by "… and N more". The
  callee-scope errors of one component have the same cap, and an error
  quotes at most 200 characters of an expression. One missing slot is
  reported bare. A package that fails to load is compiled once, and is
  reported once however many call sites name it.
- **Hygiene: a callee's `For` binding never captures a consumer name**
  (UI29 §3.4, backlog 6f1m). Two kinds of name come from outside the
  callee and can land inside one of its loops: a consumer value bound
  into the callee (`title: row`, read by `Text ( content: title )` in
  the callee's `For ( each: slot: rows , as: row )`), and the children
  a caller splices into a child mount that sits inside a callee loop.
  Both are the consumer's names. Before substitution, the inliner looks
  at each callee `For`: if its `as:` or `index:` binding (compared in
  camelCase, the spelling every emitter gives an identifier) is a name
  that a substituted value or a spliced child would bring into its
  body, the binding is renamed to a fresh name, `<name>-in<n>` with the
  smallest `n` that no name in the callee, the bound values or the
  children already uses. Every use of the binding in the body is
  renamed with it: bare prop values in name positions, `each:` of a
  nested `For`, and bare names in expressions; a nested `For` that
  binds the same name again ends the rename for its own body. Literal
  positions (see "Callee scope") are not uses. A binding that captures
  nothing keeps its authored name, so the output of every layout that
  was not miscompiled is unchanged.

  **Choosing `n` costs O(1) amortized (#22375).** Searching from `n = 1`
  on every rename made each one step past every `<name>-in<k>` already
  taken. A layout with K loops binding `row-in1 … row-inK` and B
  capturing loops binding `row` cost O(B × (K + B)) per mount:
  K = B = 12,000 took 148 s for one mount.

  So the search keeps, per binding name, the next `n` to try. The key is
  the name's camelCase spelling, the spelling the taken set uses, so
  `row-a` and `rowA` share one counter.

  Names are only ever added to the taken set, so every `n` below a
  counter is still taken. The first free `n` from the counter is
  therefore the smallest free `n`, and the output is unchanged. Each
  taken name is stepped past at most once per counter, so choosing every
  fresh name for one mount costs O(B + K).

  **A loop's body is walked once, however many of its binders are
  renamed.** The analyzer accepts a `For` that repeats `as:` or
  `index:`. Renaming each capturing binder walked the whole body again,
  so P binders over N nodes cost O(P × N), and the budget charged none
  of it: P = N = 20,000 took 48 s for one mount.

  Now every capturing binder of a `For` gets its fresh name first, and
  the body is walked once with the whole renaming. A name bound twice
  keeps its first fresh name for its uses, as before: the second rename
  found every use already renamed. A nested loop that binds one of the
  names again shadows only that name, for its own body. The shadowed
  names are a stack along the walk, not a copy of the renaming per loop.
  So the rename walks of one mount cost O(N) for each enclosing renamed
  loop, at most `max_depth` of them.

  **A loop binds at most two names, and only a loop copies the scope.**
  Its review found the same cost in another place. Once renamed, P
  repeated binders are P distinct names. Every walk that tracks the
  names in scope (binding, hygiene, the callee scope check) copied the
  whole scope at every node, so that was O(P × N) too: 37.7 s at
  P = N = 20,000. A legal layout paid a smaller version of it, with 60
  nested loops over 50,000 nodes taking 26 s.

  - The analyzer now refuses a repeated `each:`, `as:` or `index:`
    (UI29 §3.1, #22424).
  - Each walk keeps the names in scope in one set, changed in place: a
    `For` adds the names it binds that are not bound yet, and takes them
    out again after its body. Nothing copies a scope.

  Lending the scope at non-loop nodes and copying it only at a `For`
  was not enough. Every `For` was still copied once per enclosing loop,
  because the capture check walks each loop's body. Its review measured
  61 nested loops around 50,000 sibling loops at 22 s for one mount.
  The analyzer's walks (`validate`, the bare-name check) had the same
  copies. The bare-name check also bound every repeated `as:`, so a
  refused 20,000-binder loop took 18 s before its error came back. With
  sets changed in place, a node costs at most two inserts and two
  removes in each walk.

  **A bound value's names are found once per mount (#22434).** To learn
  what substitution brings into a loop's body, the capture check
  re-scanned the whole bound value every time the body read it:
  re-tokenising it, camelCasing every name and inserting each into a
  set. It asked again for every enclosing loop, once to look for a
  capture and once to rename. K reads of a V-name value under D loops
  cost O(K × V × D), and the byte budget charged none of it, because the
  check runs before substitution. One loop with K = V = 16,000 took
  36.7 s. The same value written by the package itself, with nothing
  hostile from the consumer, took 22.2 s, and 60 nested loops took 91.7 s
  at K = V = 4,000.

  Now:
  - each binding's names are found once per mount, in camelCase;
  - a loop's body yields the set of bindings it reads (a `slot:` or
    `emit:` prop, a `slot:` name in an expression, or a bare name no loop
    binds), each at most once, however often it is read;
  - each of the loop's binders (at most two, UI29 §3.1) is looked up in
    those bindings' names; and
  - when the caller's children splice into a mount inside the loop, a
    binder is looked up in the children's names where they are. They
    used to be copied into each loop's set, which cost O(children) per
    enclosing loop.

  So the capture check costs O(N + B) per enclosing loop for a body of N
  nodes and expression bytes reading B bindings, plus one scan of every
  bound value per mount. N counts the body's expression text, which is
  re-tokenised at every enclosing loop, so the check over a nest of depth
  D costs O(D × body bytes). Each loop that is renamed walks and rewrites
  its body once more, so renaming adds O(body bytes) per renamed loop.
  Neither is charged before it runs (#22491). The names a loop is judged
  against are unchanged, so every rename is the same as before.
- **The message.** It names the package and component, and gives the fix.
  The "give it a default" half is offered only for `text`, `number` and
  `bool`, the types that can have one today.

Two departures from this section:

- There is no "mark it optional" marker. The marker is `= <default>`
  (UI13 §1).
- The layout IR carries no source spans. `call_site` is a path through the
  consumer's tree instead, for example
  `Column[app-root] > Row#2 > pkg::mosaic-pkg-lib::Card[hero]`. A named
  node shows its part name, and an unnamed one shows its 1-based position
  among its siblings.

Until this was built, a missing binding surfaced as the consumer's
misleading `UnknownSlot`, or not at all.

**Implementation note: `UndeclaredPackageReference` (2026-10-26,
mosaic-package-publishing-v1 §10 Phase 1b).** §2.2 says versions live in
`[dependencies]`, but nothing required a referenced package to be listed
there. Any package on the search path could be inlined, with no version
checked (publishing-v1 §7.4) and no build-graph edge. Now:

- **The rule.** Every `pkg::P::C` call site must name the referencing
  package itself or a dependency it declares.
- **Which manifest.** Inside a package component's layout, the declared set
  comes from that package's own manifest. For the layout being resolved, it
  comes from the consumer manifest the caller supplies with
  `LayoutPackageResolver::with_consumer`. Package builds and
  `mosaic-compile` with a package manifest supply it. With no consumer
  manifest, only nested references are checked.
- **When it runs.** In the same pre-substitution walk as
  `SlotBindingMissing`, so both kinds of error come back in one `Multiple`.
- **How often.** Each undeclared package is reported once per referencing
  manifest, at its first call site.

---

## 8. Migration plan

UI34 lands as a sequence of small PRs.  None are individually scary:

1. **PR-1 (this spec).**  Doc only.  No code changes.
2. **PR-2 — grammar & AST.**  Adds `DOUBLE_COLON` token, `pkg`
   keyword, `qualified_name` rule, `LayoutNode.package` field.
   Existing `.mll` files compile unchanged.  Tests cover the parser
   accepting / rejecting qualified tags; no resolver yet, so a
   qualified tag fails analysis with `UnresolvedPackageReference`.
3. **PR-3 — resolver.**  Implements §5 inside `mosaic-compile`.
   First exercise target: a synthetic test consumer that
   references `pkg::mosaic-pkg-grid::Grid`.
4. **PR-4 — demo rewire.**  Collapses
   `code/programs/mosaic/visicalc/Grid.desktop.mll` from its inlined-grid
   shape to the `pkg::mosaic-pkg-grid::Grid (...)` reference.  No
   visual change in the running app; the React-emitted Grid.tsx is
   byte-identical to today because the resolved subtree is the same.
5. **PR-5..N — other demos.**  Each non-React demo (`visicalc-html`,
   `visicalc-webcomp`, `visicalc-swiftui`, `visicalc-qt`,
   `visicalc-flutter`, `visicalc-compose`, `visicalc-android`) gets:
   - A consumer `.mll` written against the kernel primitives (or
     reusing `pkg::mosaic-pkg-grid::Grid` directly).
   - Its hand-written grid file deleted.
   - Its build script updated to invoke `mosaic-compile` with the
     right backend.

Each PR is independently green and reviewable.  PR-4 is the proof
the cross-package compile loop works end-to-end on the React
backend; PR-5..N validate that no per-backend resolver code was
needed.

---

## 9. Open questions

- **Package discovery in monorepo vs polyrepo.**  Today every package
  lives under `code/packages/`.  When packages start coming from
  outside the repo (vendored via Cargo / npm / RubyGems), the
  `--package-search-path` default needs to expand.  Not in scope for
  UI34 — explicit `--package-search-path` is enough until the polyrepo
  story lands.
- **Diamond resolution.**  Two packages A and B both depending on a
  third package C is fine because resolution is purely structural
  (we re-resolve C from source every time).  Once we add a build cache
  the cache key includes C's package root, so identical C resolves to
  identical AST — no diamond hazard.
- **Cross-package style overrides.**  The consumer's `.msl` can target
  the resolved sub-tree's parts by their inlined names: the authored
  name for the first mount (`cell`), and the suffixed name for later
  ones (`cell-m2`, §5 step 4). Whether to also allow a friendlier
  re-export syntax is left for UI35.

---

## 10. Backwards compatibility

UI34 is purely additive.  The only break is the new `pkg` keyword,
which the grammar audit confirms is unused as a slot / part / prop
name anywhere in the in-repo `.mll` corpus.  The grammar test suite
catches any regression.
