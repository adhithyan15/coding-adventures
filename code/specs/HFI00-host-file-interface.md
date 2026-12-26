# HFI00: the host file interface

## 0. Status and scope

**Status: draft; owner decisions of 2026-12-26 applied; §21 verification pending.** Specification only. No code, crate, manifest, schema,
catalog or CI job ships with this document, and nothing in it is implemented
or qualified. Every guarantee below is a **design requirement**, not an
established fact.

"HFI" means *host file interface*. The first draft was numbered HFS00; it was
renamed (decision 10, §1.3) so that nobody reads it as Apple's HFS+ volume
format, which this document always writes as "HFS+ (Apple)". The crates keep
the names `host-fs-*`.

Three marks say where a statement comes from. They matter, because this
document was written without access to the web:

| Mark | Meaning |
|---|---|
| **[repo]** | Read in this repository, at the place cited. |
| **[mem]** | Written from memory of an operating system's or standard's behaviour. It **must be verified against the primary source** before the backend that relies on it is written. §21 lists every such item by number (`V1`, `V2`, ...). |
| **[design]** | Decided by this spec. |

An unmarked sentence in a design section is **[design]**.

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

## 1. Purpose

Reusable code in this repository must not call the host's file APIs. It must
receive a narrow capability from the application that links it (CLAUDE.md
rules 16 to 19, [VER00 §8.6.4](VER00-verified-shipping-program.md#864-libraries-take-capabilities-as-arguments)).
For files, nothing yet exists in Rust that a library can be handed. This spec
defines it:

- **one interface**: a directory handle and a file handle, with a small set
  of read-only operations whose meaning is the same everywhere;
- **many backends**: Linux, macOS, the BSDs, Windows, WASI, the browser, and
  an in-memory fake. An application picks one at its boundary and injects it.
  Library code never learns which C library, system call or JavaScript API is
  underneath;
- **one list of guarantees** that every backend answers honestly, so that a
  consumer can refuse to start on a backend that cannot keep its promises,
  instead of failing, or silently being unsafe, half way through a load.

### 1.1 Why now

The first consumer is the SafeX directory module loader, `safex-module-dir`
([SAFEX23 §7.3](SAFEX23-snippets-and-modules.md), on the branch
`fix/safex-module-dir-hardlink`; SafeX is not on `main` yet). **[repo]** It:

- walks from one directory handle with `openat` and `O_NOFOLLOW`, asks the
  **open handle** for type, size and link count (`fstat`), asks the **name**
  without following links (`statat`), and reads the directory to wait out a
  rename in progress (one `getdents64`);
- takes those four calls from the third-party crate `rustix`;
- is Unix-only: elsewhere `DirectoryLoader::open` fails;
- tests the order of its five "looks" through a private trait, `Looks`, and
  tests the race itself with a soak that passes "most of the time" when the
  loader is broken.

The owner is dropping `rustix`. The loader will be rebuilt on this interface
(§16) and is its acceptance case.

### 1.2 The owner's decisions

These are requirements. Each later section says which it serves.

| # | Decision | Where |
|---|---|---|
| D1 | Rust first; the contract is shaped so the capability tooling can later generate it for other languages. | §17 |
| D2 | Read-only first. Writing is a later phase, sketched only. | §5, §18 |
| D3 | The core interface is synchronous. The browser backend must meet it. | §9.7 |
| D4 | Every backend reports a queryable set of guarantees. A consumer checks it **once, at construction**, and refuses if anything it needs is missing **or unknown**. Unknown never counts as present. | §6 |
| D5 | Unsafe code lives only in small backend crates. The interface, the in-memory backend, the fake and every consumer forbid it. | §13, §15 |
| D6 | The fake is a first-class backend: deterministic, with fault and race injection. Real backends keep a race soak as a canary. | §11, §12.4 |
| D7 | One conformance suite for every backend, the fake included, with negative controls. It includes the SafeX loader's attack tests. | §12 |
| D8 | No new third-party dependencies ([B06](B06-zero-dependency-migration.md)). | §10 |
| D10 | **No binding crates.** In the owner's words: "As long as libc and windows-sys and others are provided natively by the OS and not crates we are adding, I am good to go." The backends use what each operating system itself provides (its system calls, its own C library, its own DLLs) through declarations written in this repository. The `libc`, `windows-sys`, `rustix`, `wasi`, `wasm-bindgen` and `js-sys` crates are not used. | §10 |
| D12 | **Talk to each OS version directly, lock it in place, and reach far back.** In the owner's words: "I wouldn't approve adding new dependencies. I would love for us to figure out how to directly talk to OS versions and lock that in place. I know things might break in that regard. But the maintainers of libc and others also have to maintain that stuff. So, we will have an agent on standby looking at what might be broken and fixing it. I want our support to be extensive. We should be able to go back all the way to the oldest OSes possible. We can start with the most popular ones and then slowly add old versions if we can. And our own OS just becomes one more thing we can add support to." | §10.7 to §10.10, §13.3 |
| D11 | **Our own operating system must fit.** In the owner's words: "think about the possibility that we might build our own OS. So, this should be able to support that without any issues". The core is `no_std`, assumes nothing of POSIX, and the backend boundary is a stated porting boundary. | §8.1, §9.10 |
| D9 | "Every Linux distribution" means kernel version, C library and file system. Feature detection fails closed. | §9.2 |

### 1.3 Decisions of 2026-12-26

The first draft ended with twelve open questions. They are settled as
follows, and the text below already reflects each one. (Decision 6 is D10
above, in the owner's words. For the other eleven, the owner accepted the
recommended answers on 2026-12-26, on the condition that became D10: "As long
as libc and windows-sys and others are provided natively by the OS and not
crates we are adding, I am good to go.")

| # | Question | Decision | Where |
|---|---|---|---|
| 1 | May `Qualified` evidence count as Present? | Yes, but **only for the exact recorded tuple, and only while CI re-runs the soak on that tuple**. | §6.1, §13.2 |
| 2 | May an application assert a guarantee? | Yes (`Asserted`), and **every consumer must opt in explicitly**; the default `require` never accepts it. | §6.1, §6.3 |
| 3 | Does the SafeX loader accept `Asserted`? | **Never.** | §16.2 |
| 4 | Containers on overlayfs? | **Qualify overlayfs in P2.** Until then it is refused. | §9.2.5, §20 |
| 5 | A default for `WriterModel`? | **No default.** | §16.2 |
| 6 | `libc` and `windows-sys` now, own declarations later? | **Superseded by D10**: own declarations from the start, no binding crate. | §10 |
| 7 | WASI: own imports or wasi-libc? | **Our own preview 1 imports.** Preview 2 comes later. | §9.6 |
| 8 | One in-memory crate or two? | **Two**: `host-fs-memory`, production code (the browser snapshot uses it), and `host-fs-fake`, a separate test-only fault-injection backend. | §11, §15 |
| 9 | A host-native name type? | **Portable names only** in phase 1. | §4.2 |
| 10 | The identifier | **Renamed to HFI00.** Crate names stay `host-fs-*`. | §0 |
| 11 | Windows cloud placeholders are refused with every other reparse point. | **Acceptable**: it fails closed. | §9.5 |
| 12 | Where is the dependency rule enforced? | **In the existing capability analyzer** (`ca-capability-analyzer`, [VER08a](VER08a-rust-capability-analyzer.md)). | §15.2 |

## 2. Where it sits

```text
 ┌──────────────────────────── application boundary ───────────────────────────┐
 │  main():  let root = host_fs_native::open_root("rules/")?;   // the ONLY path │
 │           let loader = DirectoryLoader::new(root, ...)?;     // checks §6     │
 │           compile(source, &loader)                                           │
 └───────────────┬───────────────────────────────────────────────┬─────────────┘
                 │ chooses and mints                              │ injects
                 ▼                                                ▼
 ┌─── backends (one per host) ────────────────┐      ┌─── consumers ────────────┐
 │ host-fs-linux    unsafe: raw system calls  │      │ safex-module-dir         │
 │ host-fs-posix    unsafe: the system's libc │      │ later: bounded-source-   │
 │ host-fs-windows  unsafe: ntdll             │      │   file, storage-fs, ...  │
 │ host-fs-wasi     unsafe: WASI imports      │      │ #![forbid(unsafe_code)]  │
 │ host-fs-browser  safe; fills a memory tree │      │ see only Dir, File, Name │
 │ host-fs-memory   safe; no_std; immutable   │      │                          │
 │ host-fs-fake     safe; tests only; faults  │      │                          │
 │ (host-fs-vos     our own OS, §9.10)        │      │                          │
 └───────────────┬────────────────────────────┘      └───────────┬──────────────┘
                 │ implements the SPI (§8)                       │ uses the API
                 ▼                                               ▼
 ┌──────────────────────────────── host-fs ────────────────────────────────────┐
 │ interface crate. #![no_std] + alloc. #![forbid(unsafe_code)]. No host call.  │
 │ Dir, File, Name, Rights, Metadata, FileId, FsError                           │
 │ Guarantee, GuaranteeReport, require() -> Assured                             │
 │ provided algorithms: bounded read, sorted bounded listing, one-name open     │
 └──────────────────────────────────────────────────────────────────────────────┘
```

Authority flows **down the left and across the top only**. A consumer
receives a `Dir`. It cannot make one that reaches the host, cannot turn one
into a path, and cannot reach a backend crate.

### 2.1 What this builds on, and does not repeat

| Existing | What it already gives **[repo]** | What HFI00 adds or changes |
|---|---|---|
| [VER00 §8.6.4](VER00-verified-shipping-program.md#864-libraries-take-capabilities-as-arguments) | The rules: handles are descriptors and not path prefixes, attenuation, no recovering the parent, no forging, sealed construction, no shared mutable globals. | Applies each rule to Rust file handles (§4). |
| [Spec 13](13-capability-security.md), [D21](D21-capability-cage.md) | The `fs` category and its actions `read`, `write`, `create`, `delete`, `list`; "friction engineering", not a sandbox. | Maps each action to a fixed group of operations (§4.3). No new category or action. |
| [capability-cage-rust](capability-cage-rust.md), crate `capability-cage` | `secure_file::read_file(manifest, path)` behind a **process-global** `Backend` set by `with_backend`. Path strings, glob matching. | Not reused. A path plus a global backend is what rules 16 to 18 now forbid for new code. HFI00 is the handle-based replacement for file access in Rust; migrating `capability-cage` callers is out of scope. |
| [D21a](D21a-typescript-capability-lane.md) | The TypeScript lane's proposed `FsDir`, `FsErrorKind`, simulated host and fault plans. It states that its Node adapter **cannot** defend against a concurrent writer, and fails closed "until a backend exists" with handle-relative opens. | HFI00 is such a backend contract, for Rust, synchronous. It reuses D21a's error-kind names where the meaning is the same (§5.5) and its rule that injected mutations are **data, not code** (§11). It adds what D21a lacks: a per-backend guarantee report. |
| [D21b](D21b-single-snapshot-reader-adoption.md) to D21l | A sealed read capability for **one already selected resource**. | Complementary. A `File` from §4 is the natural native source of such a snapshot. HFI00 covers the directory case those documents leave to "their own contract". |
| [VER38](VER38-host-capabilities-as-warrant-contracts.md) | Host contracts written in Warrant (`host-text-read`, `host-entry-list`), keyed tables, no paths. | A Rust adapter for those ports can be built on `Dir` and `File`. §17 says how this contract could later be a Warrant host contract. |
| [VER23a](VER23a-rust-effect-modules.md) | Generated `src/capabilities.rs` witness tokens; says plainly that the Rust compiler does not stop code naming `std::fs`. | Same honesty (§4.4). The generated module of a consumer would export the `Dir` and `File` **types it accepts** and nothing callable. |
| [VOS02](VOS02-interface-contracts-and-profile-linking.md) | One contract package, several implementations with a declared kind (`production`, `reference`, `any`), obligations every implementation carries. | The same shape, without VOS tooling: `host-fs` is the contract package, native backends are production implementations, `host-fs-fake` is the reference, and the conformance suite is the obligation set (§12). §9.10.4 takes this further for our own OS. |
| [VOS00](VOS00-verified-os-program.md), [VOS01](VOS01-component-contract-model.md), [VOS04](VOS04-component-catalogue.md) | The verified OS program. Kernel components are `no_std`, heap-free leaves with contracts. A file system is "a subsystem with its own server spine", with leaves `dir`, `extent`, `bcache` and `fdtable` (handle to object); it has **no backlog row and no interface yet**. | §9.10 proposes that this document's operation table and guarantees be the client-side contract of that file-system server, so that there is one contract and not two. That is an intention; VOS has not decided it. |
| Crates `file-system`, `storage-fs`, `storage-core`, `bounded-source-file` | A teaching VFS (D15); a record store over `std::fs` paths; a bounded reader over a path. **None defines a handle type** that could be reused. | `bounded-source-file`'s read rule (size first, then `limit + 1`) is the model for §5.3. `storage-fs` is a candidate consumer of the write phase (§18). |
| Crates `capability-os-sandbox`, `capability-runtime-conformance` | Kernel sandbox plans; a seccomp-BPF builder and a runtime gate. | Reused by the CI matrix to simulate old kernels and filters (§14). |

### 2.2 Non-goals

- **Not a sandbox.** An interface cannot stop code that names `std::fs`. The
  analyzer, the runtime gate and review do that (rule 19; §19.3).
- **Not a path library.** There is no path type, no join, no normalise, no
  canonicalise, and no operation that takes more than one name component.
- **Not `std::fs` again.** No permissions, owners, extended attributes,
  timestamps for display, memory mapping, locking, watching or async I/O.
- **Not a virtual file system for programs to mount things in.** The fake is
  a backend, not a general VFS; D15's `file-system` crate stays what it is.
- **No timeouts.** A hung network or user-space file system hangs the call
  (§19.2).
- **No migration plan** for existing packages. Rule 17 says to migrate when a
  package is next worked on.

## 3. Words

| Word | Meaning |
|---|---|
| **Handle** | An open reference to one directory or one file. It is the object itself, not a name for it: renaming the object does not change what the handle means. |
| **Name** | One path component, validated (§4.2). Never a path. |
| **Root** | The first directory handle, minted at the application boundary. |
| **Backend** | The code that implements the handle operations for one kind of host. |
| **Volume** | One mounted file system instance. Guarantees are properties of a backend **on a volume**. |
| **Guarantee** | A precisely defined property a backend may have (§6). |
| **Look** | One question asked of the system about a handle or a name. |
| **Writer** | Another party that changes the tree beneath the root while a consumer works. |

## 4. The handle model

### 4.1 Two handles

```rust
pub struct Dir  { /* private */ }   // an open directory
pub struct File { /* private */ }   // an open regular file, read-only in phase 1
```

- A `Dir` can open a child directory or a child file **by one name**, look at
  itself, look at one name, and list its names.
- A `File` can look at itself and read bytes at an offset.
- There is no operation that goes up, no operation that takes a host path, and
  no operation that returns one.
- Both are `Send + Sync`, are closed when dropped, and are **not** `Clone`,
  `Serialize`, `Default` or constructible from integers.
- `Debug` prints the kind of handle and its rights. It never prints a path, a
  descriptor number or an identity.

**No operating system is assumed.** `host-fs` is `#![no_std]` and uses only
`core` and `alloc`. None of its types mentions a path, an `OsStr`, a file
descriptor, `std::io::Error` or `std::fs`. Paths, descriptors and host error
numbers exist only inside backend crates. Nothing in §4 to §8 means anything
specific to POSIX; where a POSIX word is used as an example ("symbolic
link", `errno`), the definition beside it is the general one.

**Why single components.** Every escape the SafeX loader had to defend
against (`..`, an absolute path, a symlink in the middle of a path) is a
property of multi-component resolution. If no operation resolves more than
one component, and that one is opened without following links, those escapes
have nothing to act on. A consumer that needs `a/b/c` walks it: three opens,
three handles.

### 4.2 Names

A `Name` is a validated single component. It is the **only** way to say which
child is meant.

```rust
pub struct Name(/* private: a String */);
impl Name {
    pub fn new(text: &str) -> Result<Name, NameError>;
    pub fn as_str(&self) -> &str;
}
```

`Name::new` accepts a string only if **all** of these hold. The rules are the
union of what every supported host forbids, so that a name valid on one
backend is valid on all of them. **[design]**

| # | Rule | Why |
|---|---|---|
| N1 | Not empty; at most 255 bytes of UTF-8 and at most 255 UTF-16 units. | Common limit: 255 bytes on most Unix file systems, 255 UTF-16 units on NTFS. **[mem V1]** |
| N2 | Not `.` and not `..`. | No self or parent reference. |
| N3 | No `/`, no `\`, no NUL. | No separator on any host; NUL ends a C string. |
| N4 | No code point below U+0020, and not U+007F. | Windows forbids 1 to 31; control characters also corrupt logs. |
| N5 | None of `< > : " \| ? *`. | Windows forbids them; `:` also selects an alternate data stream on NTFS. |
| N6 | Does not end in a space or a dot. | The Win32 layer strips them, so two names would mean one file. |
| N7 | Is not a Windows device name, compared without regard to ASCII case, with or without an extension: `CON`, `PRN`, `AUX`, `NUL`, `COM0` to `COM9`, `LPT0` to `LPT9`, and the same with the superscript digits `¹ ² ³`. | As [SAFEX23 §7.2](SAFEX23-snippets-and-modules.md) **[repo]**; the superscript forms are **[mem V2]**. |
| N8 | Valid Unicode scalar values only (this is what `&str` already means). | No unpaired surrogates, no invalid UTF-8. |

`Name::new` does **not** fold case and does **not** normalise Unicode. Two
different `Name`s may still mean one file on a host that folds or normalises;
that is the guarantee `name-exact` (§6.2), not a property of the type.

**The brand is not trusted.** Every backend MUST re-run the same validation
function on entry to every operation that takes a name, exactly as D21a §5.1.1
requires of its adapters. **[repo]** The function is exported by `host-fs` so
that there is one copy.

**Names that come back from a listing** are a different type, `EntryName`.
It holds the entry's name as the backend received it, as opaque bytes in the
backend's own encoding (the core does not interpret them, and has no
`OsStr`), plus the `Name` if the entry passes N1 to N8.
`EntryName::to_name()` returns that `Name`. An entry without one is reported,
counted, and cannot be opened.

**Portable names only (decision 9).** Phase 1 has no host-native name type.
A file whose name is legal on its host but fails N1 to N8 (`a:b` on Linux)
can be seen in a listing and cannot be opened.

### 4.3 Rights and attenuation

A handle carries a set of rights. In phase 1 there are two, and they map one
to one onto the manifest actions of Spec 13:

| Right | Manifest action | Operations it allows |
|---|---|---|
| `Read` | `fs:read` | `open_dir`, `open_file`, `metadata`, `name_metadata`, `File::read_at`, bounded read, one-name open |
| `List` | `fs:list` | `open_dir`, `list` |

`open_dir` needs either right, since both need to walk. The directory reads
made inside a one-name open (§7) are covered by `Read` in the type system, but
a consumer that uses it MUST also declare `fs:list` in its manifest, as the
SafeX loader does today, because a system-call filter has to allow the
directory read. **[repo]**

A handle can only be made **narrower**:

| Attenuation | Result |
|---|---|
| `dir.restrict(rights)` | A new `Dir` for the same directory whose rights are the **intersection** of the old set and `rights`. |
| `dir.open_dir(name)` | A `Dir` for the child with the parent's rights. This is "only this subdirectory". |
| `dir.only(&[names])` | A new `Dir` for the same directory that will open **only** the listed names, as files, and will not list. This is rule 18's "reading one file grants that exact file": the name is granted, so an atomic save that replaces the file is still readable. |
| `dir.open_file(name)` | A `File`: authority over exactly one object, whatever later happens to its name. |

There is no operation that returns a handle with more rights than its source,
and none that returns the parent directory. A child handle keeps no reference
to its parent handle.

**Who enforces it.** Rights are checked in the interface crate before the
backend is called. That makes them **library-enforced**: they stop honest
code from going wider, and they are worth nothing against code that reaches
around the interface. Where the host can enforce a narrowed handle itself
(FreeBSD Capsicum rights on a descriptor **[mem V3]**), the backend SHOULD ask
it to and report the guarantee `kernel-attenuation` (§6.2).

### 4.4 Sealing and unforgeability, in Rust

What VER00 §8.6.4 requires, and how Rust gives it here:

| Requirement **[repo]** | In this design |
|---|---|
| Handles are descriptors, not path prefixes. | A `Dir` wraps the backend's open object (a descriptor, a `HANDLE`, a WASI fd, a tree node). No string prefix is ever compared. |
| A handle cannot recover its parent's authority. | Fields are private. No accessor returns the backend object, a raw descriptor, a path or the parent. The backend trait has no `Any` supertrait, so a consumer cannot downcast. |
| Handles cannot be serialised, recreated or forged. | No `Clone`, `Serialize`, `From<RawFd>`, `Default`. With `#![forbid(unsafe_code)]` a consumer cannot conjure one with `transmute`. |
| Libraries hold no ambient grants. | A library's `Cargo.toml` MUST NOT depend on any backend crate or on `host-fs-native` (§15.2). It depends on `host-fs` only. |
| Construction is sealed. | See below. |
| No shared mutable global state. | `host-fs` has no `static mut`, no global registry, no `with_backend`. A backend's state lives in the handles it returned. (The browser's later live mode would need one exception; §9.7.) |

**What "sealed" means here, honestly.** A `Dir` can be built from any value
that implements the backend trait (§8), and that constructor is public,
because backend crates are separate crates. So a library *can* write its own
backend and wrap it in a `Dir`. That is harmless: such a `Dir` reaches only
what the library could already reach. VER38 §4.3 makes the same point about
its ports. **[repo]** A handle is unforgeable in the sense that matters:
**no safe code can produce a `Dir` that reaches a host directory without
holding a backend crate**, and backend crates are linked only by
applications.

Rust does not enforce that last clause. A library can add `host-fs-linux` to
its `Cargo.toml`, or call `std::fs` directly. Three independent checks cover
it, and none is claimed to be sufficient alone (rule 19): the dependency rule
of §15.2, the capability analyzer's name allow-list (VER08a), and the runtime
gate (VER08b).

### 4.5 Minting a root

Only a backend crate can turn something the host understands into a `Dir`,
and only an application may link one.

```rust
// in host-fs-linux (and the same shape in every backend that has host paths)
pub fn open_root(path: &Path, options: &LinuxRootOptions) -> Result<Dir, RootError>;
```

- This function, its `Path` and its options type belong to the **backend**.
  The core has no minting function that takes a path, because not every host
  has paths: WASI mints from a preopened descriptor, the browser from a
  directory handle, our own OS from a handle it was given at start (§9.10).
- `path` is the application's own. It **is** followed, symbolic links
  included, exactly as today's `DirectoryLoader::open`. **[repo]**
- The directory is opened once. Later changes to what the path names do not
  move the root.
- The backend works out the guarantee report (§6) for the root's volume
  **before** it returns, and stores it in the root. Every handle derived from
  the root shares that report.
- A backend's options have no default that widens anything: they carry the
  rights to grant (default: `Read` only), backend-specific choices (Linux:
  the probing mode, §9.2.3) and any application assertions (§6.1).
- There is no process-wide root, no "current directory" handle, and no
  function that returns a handle for `/`.

## 5. Phase-1 operations

### 5.1 The operations

All are synchronous and take `&self`. None blocks on a FIFO or a terminal.

| Operation | Needs | Result | Exact meaning |
|---|---|---|---|
| `Dir::open_dir(&Name)` | `Read` or `List` | `Dir` | Open the child called `name` if, **as opened**, it is a directory on the same volume. A symbolic link, junction or other reparse point is never followed: `SymlinkRefused`. A non-directory: `NotDirectory`. |
| `Dir::open_file(&Name)` | `Read` | `File` | Open the child for reading without following a link, without blocking, and without it becoming the controlling terminal. Then ask **the open handle** what it is. Anything but a regular file is closed and refused: `SymlinkRefused`, `IsDirectory`, or `NotRegularFile` for a FIFO, socket or device. |
| `Dir::metadata()` | `Read` or `List` | `Metadata` | What this open directory is now. |
| `Dir::name_metadata(&Name)` | `Read` | `Metadata` | What `name` means now, **without following a link**. A link is reported as `Kind::Symlink`; nothing about its target is revealed. |
| `Dir::list(ListLimits)` | `List` | `Vec<DirEntry>` | Every name in the directory, with a kind hint, sorted (§5.4). Fails with `TooManyEntries` instead of truncating. |
| `File::metadata()` | (held) | `Metadata` | What this open file is now. Asked of the handle, never of a name. |
| `File::read_at(offset, &mut [u8])` | (held) | `usize` | Read up to `buf.len()` bytes at `offset`. Returns 0 at the end. May return fewer bytes than asked. Has no cursor: two callers do not disturb each other. |
| `File::read_bounded(max_bytes)` | (held) | `Vec<u8>` | The whole file if it is at most `max_bytes` long, else `TooLarge` (§5.3). Provided by the interface crate. |
| `Dir::open_file_one_name(&Name, &OneName)` | `Read` | `(File, Metadata)` | As `open_file`, and the file is known by one name, this one (§7). Provided by the interface crate. |
| `Dir::guarantees()` | (held) | `&GuaranteeReport` | The report of the root this handle came from (§6.3). |
| `Dir::require(&[Guarantee])` | (held) | `Assured` | §6.3. |

Rules that hold for every operation:

- **No ambient lookup.** An operation acts on the handle it was called on and
  at most one name. It never consults a working directory or an environment
  variable.
- **Interrupted calls are retried** inside the backend. `Interrupted` is not a
  result a consumer sees.
- **A refusal leaves nothing behind**: a handle opened and then refused is
  closed before the error is returned.
- **Same volume.** `open_dir` and `open_file` refuse a child on a different
  volume from the root: `CrossesVolume` (§6.2, `same-file-system`).

### 5.2 Metadata and identity

```rust
pub struct Metadata {
    pub kind: Kind,                  // Dir | File | Symlink | Other
    pub size: u64,                   // bytes, for a File; 0 otherwise
    pub id: Option<FileId>,          // Some only if `stable-file-id` is Present
    pub links: Option<u64>,          // Some only if `link-count` or `no-hard-links` is Present
    pub stamp: Option<ChangeStamp>,  // Some only if `name-change-stamp` is Present
}
```

- **`FileId`** is opaque: a volume part and an object part (room for a 64-bit
  volume serial and a 128-bit object id, the largest any backend needs
  **[mem V4]**). It supports `==` and hashing and nothing else. Two `FileId`s
  from the **same root** are equal exactly when they are the same file
  object. Comparing ids from different roots is not an error and means
  nothing.
- **`links`** is the number of names the file has on its volume. Where
  `no-hard-links` is Present it is always `Some(1)` for a file.
- **`ChangeStamp`** is opaque and supports only `==`. It is not a time and
  must not be shown, ordered or stored.

**The masking rule. [design]** A backend hands the interface crate whatever
the host said. The interface crate then **sets to `None` every field whose
guarantee is not Present in the root's report.** A consumer that did not
check gets `None`, not a number that happens to be wrong. A FAT volume's
made-up inode number and constant link count of 1 never reach a consumer.
This is done in one place, in `host-fs`, so that no backend can forget it.

### 5.3 Bounded reads

`File::read_bounded(max_bytes)` is the only way phase 1 offers to read "the
whole file", and it is the same code for every backend:

```text
 1. m = self.metadata()
    if m.size > max_bytes            -> TooLarge      (no byte has been read)
 2. read with read_at, from offset 0, in chunks of at most 64 KiB,
    until read_at returns 0 or (max_bytes + 1) bytes have been read
 3. if more than max_bytes were read -> TooLarge
    else                             -> the bytes
```

- Both checks are needed. The **size** refuses a large file before a byte is
  read. The **cap** bounds what is read anyway, because the file may have
  grown since step 1. **[repo]** (`safex-module-dir`, `bounded-source-file`.)
- **At most `max_bytes + 1` bytes are ever held.** The buffer starts at
  `min(m.size, max_bytes) + 1` bytes and never grows past `max_bytes + 1`.
- `max_bytes` MUST be less than `isize::MAX as u64`; otherwise
  `InvalidArgument`, before anything is read.
- A file that reports size 0 but has content (some virtual files) is read up
  to the cap like any other.
- A consumer MUST still check the length of what it gets back, as SAFEX23
  §7.3 requires of the SafeX core. **[repo]**

### 5.4 Listing

```rust
pub struct ListLimits { pub max_entries: u32, pub max_name_bytes_total: u32 }
pub struct DirEntry  { pub name: EntryName, pub kind_hint: Option<Kind> }
```

- The backend reads the directory through a **fresh read position** of its
  own, so that two listings, or a listing and a settle (§7), do not disturb
  each other. On Unix that means a second open of the same directory through
  the handle, never through a path.
- `.` and `..` are never returned.
- If the directory has more than `max_entries` entries, or their names total
  more than `max_name_bytes_total` bytes, the result is `TooManyEntries`.
  Nothing is truncated silently.
- The interface crate **sorts** the result by the bytes of the name, so that
  every backend returns the same order for the same tree.
- `kind_hint` is what the directory said the entry is, if it said. It is a
  hint: it was true at some moment during the read. Authority comes only from
  opening the name and asking the handle.
- A directory changed during the read may yield an entry twice or not at all;
  duplicates by name are removed. A listing is **not** a snapshot unless
  `immutable-snapshot` is Present.

### 5.5 Errors

```rust
pub struct FsError { pub kind: ErrorKind, pub op: Op, pub code: Option<i64> }
```

`FsError` is this crate's own type; it does not wrap `std::io::Error`. `code`
is whatever number the backend's host uses for its errors (an `errno`, an
`NTSTATUS`, a status of our own kernel), for logs only; the core never
interprets it. **No error, and no `Debug`
or `Display` output of any type in `host-fs`, ever contains a host path, a
name outside the handle, or a descriptor number** (CWE-209; D21a §4.4 has the
same rule **[repo]**).

Names are D21a's `FsErrorKind` where the meaning is the same (marked =);
the rest are new.

| Kind | Meaning | Example of a native cause (not part of the contract) |
|---|---|---|
| `NotFound` = | No such name. | `ENOENT` |
| `PermissionDenied` = | The host refused access to something **inside** the handle. | `EACCES`, `EPERM` |
| `NotDirectory` = | A directory was wanted and the name is something else. | `ENOTDIR` |
| `IsDirectory` = | A file was wanted and the name is a directory. | `EISDIR`, or seen on the handle |
| `NameTooLong` = | The host's own limit is smaller than N1. | `ENAMETOOLONG` |
| `InvalidName` = | A backend's re-validation of a name failed. | (none) |
| `Io` = | The device or the host failed. | `EIO` and anything unmapped |
| `Unsupported` = | This backend cannot do this operation at all. | (none) |
| `SymlinkRefused` | The name is a symbolic link, junction or reparse point. | `ELOOP`; `EMLINK` (FreeBSD), `EFTYPE` (NetBSD) **[mem V5]**; reparse attribute (Windows) |
| `NotRegularFile` | A FIFO, socket, device or other special object. | seen on the handle |
| `TooLarge` | More than `max_bytes`. | (none) |
| `TooManyEntries` | A listing limit was exceeded. | (none) |
| `CrossesVolume` | The child is on another volume, or is a mount point. | `EXDEV`; device number differs |
| `RightsDenied` | The handle lacks the right, or the name is outside `only`. | (none; checked in `host-fs`) |
| `HardLinked` | One-name open: the file has more than one name. | (none) |
| `Changed` | One-name open: the file or its name changed between looks. | (none) |
| `OutOfHandles` | The process or host ran out of descriptors or memory. | `EMFILE`, `ENFILE`, `ENOMEM` |
| `InvalidArgument` | A limit or offset is out of range. | (none) |

**Classifying a refused open.** Hosts disagree on what they say when
`O_NOFOLLOW` meets a link (`ELOOP`, `ENOTDIR`, `EMLINK`, `EFTYPE`). After a
failed open a backend MAY look at the name once, without following, **only to
choose between `SymlinkRefused`, `NotDirectory` and `IsDirectory`**. That look
never turns a failure into a success.

A missing guarantee is not an `FsError`. It is `Unmet` (§6.3), which can only
occur at construction.

### 5.6 Each operation on each backend

How each backend carries out each operation. Everything in the native columns
is **[mem]** and is restated, with its verification number, in §9.

| Operation | Linux, macOS, BSD | Windows | WASI preview 1 | Browser (snapshot mode) | Fake |
|---|---|---|---|---|---|
| `open_dir` | `openat(fd, name, O_RDONLY\|O_DIRECTORY\|O_NOFOLLOW\|O_CLOEXEC)`, then compare device with the root's | `NtCreateFile`, `RootDirectory` = parent, `FILE_DIRECTORY_FILE\|FILE_OPEN_REPARSE_POINT`; refuse if the handle has the reparse attribute | `path_open` with no `SYMLINK_FOLLOW`, `O_DIRECTORY` | look up a child node in the snapshot | look up a child node; run the fault plan |
| `open_file` | `openat(... O_RDONLY\|O_NOFOLLOW\|O_NONBLOCK\|O_NOCTTY\|O_CLOEXEC)`, then `fstat` the handle | `NtCreateFile` with `FILE_NON_DIRECTORY_FILE\|FILE_OPEN_REPARSE_POINT`; refuse reparse; require a disk file | `path_open` with no `SYMLINK_FOLLOW`, then `fd_filestat_get` | look up a file node | as above |
| `metadata` | `fstat` (through `std`, which is safe) | `GetFileInformationByHandleEx` | `fd_filestat_get` | from the node | from the node |
| `name_metadata` | Linux: open the name with `O_PATH\|O_NOFOLLOW`, `fstat` it. Others: `fstatat(AT_SYMLINK_NOFOLLOW)` | open with `FILE_OPEN_REPARSE_POINT` and attribute-only access, query, close | `path_filestat_get` with no `SYMLINK_FOLLOW` | from the node | from the node |
| `list` | Linux: `getdents64` on a second open. Others: `fdopendir` and `readdir` on a second open | `GetFileInformationByHandleEx` with a directory information class, on the handle | `fd_readdir` | the node's children | the node's children |
| `read_at` | `pread` (through `std::os::unix::fs::FileExt`, safe) | `ReadFile` with an offset (through `std::os::windows::fs::FileExt::seek_read`, safe) | `fd_pread` | copy from the node's bytes | copy from the node's bytes |
| settle (§7, §8) | one bounded directory read on the handle | one directory query on the handle | one `fd_readdir` | nothing to wait for | completes pending renames, if the profile says so |

## 6. Guarantees: what a backend promises, and how a consumer checks

### 6.1 Three states, and the evidence behind "Present"

For every guarantee in §6.2, a root's report gives one of:

| State | Meaning |
|---|---|
| **Present** | The backend holds, for this volume, a stated reason to rely on it. |
| **Absent** | The backend knows the property does **not** hold here. |
| **Unknown** | The backend cannot tell. **This is the answer whenever a backend is not sure.** |

**Unknown never counts as Present.** A check for a guarantee succeeds only on
Present. Absent and Unknown fail the same check; they are kept apart only so
that the error can say which.

Every Present answer carries its **evidence**, strongest first:

| Evidence | Meaning | Example |
|---|---|---|
| `Construction` | True by how the backend is built. | The fake; a browser snapshot cannot be renamed under the reader. |
| `Documented` | A published interface of the host promises it, **and** the backend confirmed at mint that the promise applies (kernel version, volume flag, file-system type on an allow-list). | `O_NOFOLLOW` refuses a final symlink; NTFS reports a link count. |
| `Qualified` | No interface promises it. This repository's own soak observed it on a host that matches the running one **exactly** (operating system, kernel series, architecture, file-system type), the record is checked in, **and a CI job re-runs that soak on that same tuple** (§13.2). A record that CI no longer re-runs is withdrawn, and the answer goes back to Unknown. | A directory read waits for a rename, on Linux 6.18 with ext4. |
| `Asserted` | The application said so at mint, in the backend's options. The backend could not check. | "This WASI runtime sits on ext4." |

`Qualified` exists because the most important property the SafeX loader
relies on is, in the loader's own words, "observed behaviour of one kernel
and one file system, not an interface". **[repo]** Calling that Documented
would be false; calling it Unknown everywhere would hide the one place it was
measured. `Asserted` exists so that an application can take responsibility
for a host the backend cannot see into, in the open, instead of patching the
backend. Both are settled (decisions 1 and 2, §1.3): `Qualified` counts as
Present under the conditions in the table; `Asserted` counts only for a
consumer that **opts in explicitly** with `require_at` (§6.3). The plain
`require` never accepts an assertion, and a consumer that never opts in
(the SafeX loader, decision 3) can never be satisfied by one.

### 6.2 The vocabulary

Each guarantee has a stable identifier (the first column), used in reports,
errors, fixtures and other languages. "Name change" means a link, an unlink
or a rename.

| Identifier | Present means, precisely |
|---|---|
| `no-follow-open` | `open_dir`, `open_file` and `name_metadata` never traverse a symbolic link, junction, mount-point link or any other redirecting object. If the name is one, the result is `SymlinkRefused` (or, for `name_metadata`, `Kind::Symlink`) and nothing about its target is revealed. |
| `handle-metadata` | `metadata()` describes the object the handle has open, at the time of the call, whatever has happened to its name since. |
| `no-symlinks` | The volume cannot contain a redirecting object at all. Implies `no-follow-open`. |
| `no-hard-links` | Every file on the volume has exactly one name. No name outside the root can mean a file beneath it. |
| `link-count` | `Metadata::links` is the number of directory entries on the volume that name the file, at some instant during the call. (It is **not** promised to change in step with the names; see `dir-read-serialises-rename`.) |
| `stable-file-id` | Two `FileId`s obtained through one root are equal exactly when they are the same file object. The id survives a rename. It is not reused for another object while any handle to the first is open. |
| `name-change-stamp` | Every name change of a file changes its `ChangeStamp`, except that two changes within one tick of the host's clock may leave equal stamps. |
| `name-change-stamp-strict` | Every name change of a file changes its `ChangeStamp`. No exception. Implies `name-change-stamp`. |
| `dir-read-serialises-rename` | A settle (§7) on directory `D` returns only when every name change in `D` that had begun before the settle was called has completed. After it returns, no half-done state of such a change can be seen: in particular a file whose link count a rename has already lowered is no longer what the replaced name means. |
| `same-file-system` | Every handle derived from the root is on the root's volume. A child on another volume is refused with `CrossesVolume`. |
| `no-mount-crossing` | No mount point is traversed at all, a bind mount of the same volume included. Implies `same-file-system`. |
| `name-exact` | An open by `name` succeeds only if the entry's stored name is exactly `name`: no case folding, no Unicode normalisation, no short (8.3) alias. |
| `non-blocking-open` | `open_file` returns promptly for a FIFO, a terminal or a device, never makes a terminal the controlling terminal, and the object is then refused. |
| `immutable-snapshot` | Nothing beneath the root can change after the root is minted. Implies `dir-read-serialises-rename` and `name-change-stamp-strict`, both vacuously. |
| `no-handle-inheritance` | No handle this root produces is inherited by a child process. |
| `kernel-attenuation` | A handle's reduced rights are enforced by the host, not only by this library. |

The interface crate checks a report for consistency when a root is built. A
report that breaks an "implies" above (for example `no-symlinks` Present with
`no-follow-open` Absent) is a backend bug and fails the mint.

**Guarantees are per volume, and stay true below the root** because
`same-file-system` is enforced by every native backend (§9.1): a consumer
that walks down cannot arrive on a volume the report does not describe.

### 6.3 The report, and `require`

```rust
pub struct GuaranteeReport { /* one Answer per Guarantee; fixed at mint */ }
pub struct Answer { pub state: State, pub evidence: Option<Evidence>, pub note: &'static str }

impl Dir {
    pub fn guarantees(&self) -> &GuaranteeReport;
    /// Every guarantee Present with evidence Qualified or stronger.
    pub fn require(&self, wanted: &[Guarantee]) -> Result<Assured, Unmet>;
    /// The same, with the weakest evidence the caller accepts.
    pub fn require_at(&self, wanted: &[Guarantee], floor: Evidence) -> Result<Assured, Unmet>;
}

pub struct Assured { /* private: the set checked, the floor, the root's instance id */ }
pub struct Unmet  { pub missing: Vec<(Guarantee, State, &'static str)> }
```

- `require` succeeds only if **every** listed guarantee is Present with
  sufficient evidence. Otherwise it returns `Unmet`, which lists **every**
  failing guarantee, its state (Absent, Unknown, or "Present but only
  Asserted") and the backend's note. `Unmet`'s `Display` is one line per
  item, for example:

  ```text
  the file system under this root cannot give what is needed:
    link-count: unknown (file-system type is not on the allow-list)
    dir-read-serialises-rename: unknown (no qualification record for linux 6.8 / ext4)
  ```

- `Assured` is the **proof value**. It has no public constructor. An
  operation that depends on a guarantee takes a proof by reference and checks,
  in constant time, that the proof covers what it needs and was issued by the
  **same root**. A proof from another root is `RightsDenied`.
- The interface crate defines **named bundles** for its own algorithms, each a
  newtype built by one call, so that a consumer cannot get the list wrong:

  ```rust
  pub struct OneName { /* private: an Assured and a grade */ }   // §7
  impl OneName { pub fn prove(root: &Dir, grade: Grade) -> Result<OneName, Unmet>; }
  ```

**The consumer pattern.** A consumer's constructor takes the `Dir`, calls
`require` (or a bundle's `prove`) once, and stores the proof beside the
handle. It returns `Unmet` to the application if that fails. After
construction, no operation can fail for want of a guarantee.

```rust
impl DirectoryLoader {
    pub fn new(root: Dir, writers: WriterModel, links: HardLinks)
        -> Result<DirectoryLoader, Unmet> { /* §16 */ }
}
```

### 6.4 How a backend arrives at its answers

1. **Start from Unknown** for everything.
2. Set what is true of the backend's own code (`handle-metadata`,
   `no-handle-inheritance`, `same-file-system`).
3. Ask the host what it is: operating system and kernel release, the
   volume's file-system type, the volume's own feature flags where the host
   has them. A failure to ask, or an answer that does not parse, leaves
   everything it would have decided at Unknown.
4. Look the result up in the backend's **allow-list** (§9). Only a listed
   combination can become Present or Absent. Everything unlisted stays
   Unknown. There is no "probably like ext4".
5. Look up the **qualification records** (§13.2) for `Qualified` answers.
6. Apply the application's assertions, as `Asserted`, **only to answers still
   Unknown**. An assertion never overrides Absent.

A backend MUST NOT probe by writing. A read-only root gives it no authority
to create files, so properties such as "does a rename stamp the file?" cannot
be tested at mint. They come from the allow-list or a qualification record,
or stay Unknown. (A writable scratch directory to probe in is a phase-6
option; §18.)

## 7. One-name open: the five looks

### 7.1 Where the algorithm lives

The SafeX loader's hard-link refusal is five looks in a fixed order
(§1.1). **[repo]** It could live in three places:

| Place | For | Against |
|---|---|---|
| In each consumer | No new API. | Every consumer that needs it copies a subtle security algorithm. The repository's own lessons record what happens next ("hardening added call-site by call-site reaches every call site except..."). **[repo]** |
| In each backend, as a "stable open" primitive | A backend with a better primitive could use it. | Five backends each re-implement the order and the judgement, three of them inside crates that contain unsafe code and should stay small. A mistake in one is invisible to the others' tests. |
| **In the interface crate, once, over backend primitives** | One copy, in safe code. The fake can test its order deterministically. Every backend gets it by implementing three small primitives it needs anyway. | The backend trait must expose the directory read as a primitive (`settle`). |

**Recommendation: the third.** `Dir::open_file_one_name` is provided by
`host-fs`. Backends supply only `metadata`, `name_metadata` and `settle`. A
backend where the question cannot arise says so with a guarantee
(`no-hard-links`), and the algorithm takes the short path. If a host later
offers a real atomic primitive, it becomes a new optional backend method and
a new guarantee, and the algorithm prefers it; consumers do not change.

### 7.2 The algorithm

```text
 open_file_one_name(dir, name, proof):
     file = dir.open_file(name)                    // not followed, regular file, or refused
     if proof says no-hard-links:                  // short path
         return (file, file.metadata())

     h1 = file.metadata()          // look 1: the handle
     if h1.links > 1               -> HardLinked   (stop: no later look is asked)
     dir.settle()                  // look 2: wait out a name change in progress
     n  = dir.name_metadata(name)  // look 3: the name, not followed
     dir.settle()                  // look 4: let a change that look 3 caught stamp the file
     h2 = file.metadata()          // look 5: the handle again
     judge(h1, n, h2)
     return (file, h1)
```

A look that fails ends the open with that error. No later look is asked and
no byte is read.

**The judgement.** The first row that matches decides.

| # | Condition | Result | What it catches |
|---|---|---|---|
| J1 | `h1.links > 1` or `h2.links > 1` | `HardLinked` | A second name, at the start or by the end. |
| J2 | `h1.links == 0` or `h2.links == 0` | `Changed` | Opened and then removed. |
| J3 | `n.kind` is not `File` | `Changed` | The name now means a link, a directory or nothing regular. |
| J4 | `n.id != h1.id` | `Changed` | The name no longer means the open file: it was replaced. |
| J5 | `n.links != 1` | `Changed` | The file has another name, seen through the name. |
| J6 | `h2.stamp != h1.stamp` | `Changed` | The file's names were touched between the looks: it may have been linked in again. |
| J7 | otherwise | accepted | |

Why five looks and not two is argued in the loader's own documentation and
is not repeated here. **[repo]** In short: a writer in the directory can link
an outside file in as the name, let it be opened, and rename something over
it, leaving the handle with one name, outside the root. A rename is visible
half done (count already lowered, name not yet switched), so the name is
asked only after a settle; and a file linked in again between looks is told
only by its stamp, so the handle is asked again after a second settle.

### 7.3 Two grades

The algorithm always runs all five looks when hard links are possible. What
differs is **what may be claimed** about the result:

| Grade | `OneName::prove` requires | Claim |
|---|---|---|
| `Assured` | `no-follow-open`, `handle-metadata`, `same-file-system`, and **either** `no-hard-links` **or all of** `link-count`, `stable-file-id`, `name-change-stamp-strict`, `dir-read-serialises-rename` | Against a concurrent writer inside the root, an accepted file had exactly one name, this one, at the time of the load, as far as the evidence behind each guarantee goes. |
| `Friction` | `no-follow-open`, `handle-metadata`, `same-file-system`, and **either** `no-hard-links` **or both of** `link-count`, `stable-file-id` | A file with more than one name **at rest** is refused. Against a racing writer the looks are obstacles, not a guarantee. The stamp is compared when the backend reports one. |

`Friction` is what the SafeX loader does today on every host but one, and
says so. **[repo]** It stays available because five looks that usually stop
an attacker are better than none (rule 19), but a consumer has to ask for it
by name, and SafeX has to ask the application (§16).

Neither grade can be proved on a volume where `link-count` and
`no-hard-links` are both Unknown. There, a one-name open is impossible, and a
consumer must either refuse or be told by the application that hard links
are acceptable.

## 8. The backend SPI

A backend implements two object-safe traits, in the module `host_fs::spi`.
Only backend crates and the conformance suite may name that module (§15.2).

```rust
pub trait DirNode: Send + Sync {
    fn open_dir(&self, name: &Name) -> Result<Box<dyn DirNode>, FsError>;
    fn open_file(&self, name: &Name) -> Result<Box<dyn FileNode>, FsError>;
    fn metadata(&self) -> Result<RawMetadata, FsError>;
    fn name_metadata(&self, name: &Name) -> Result<RawMetadata, FsError>;
    fn list(&self, limits: ListLimits) -> Result<Vec<DirEntry>, FsError>;
    /// One bounded read of this directory; what is read is discarded.
    fn settle(&self) -> Result<(), FsError>;
}
pub trait FileNode: Send + Sync {
    fn metadata(&self) -> Result<RawMetadata, FsError>;
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, FsError>;
}

pub fn root(node: Box<dyn DirNode>, report: GuaranteeReport, rights: Rights)
    -> Result<Dir, ReportError>;
```

What the two sides owe each other:

| The backend MUST | The interface crate does, so the backend need not |
|---|---|
| Re-validate every `Name` with the exported function. | Check rights and the `only` set before calling. |
| Never follow a link; never block; close what it refuses. | Mask metadata fields by the report (§5.2). |
| Refuse a child on another volume. | Re-check, through `metadata()`, that an opened file is a regular file and an opened directory a directory. |
| Return what the host said in `RawMetadata`, unmasked. | Sort and de-duplicate listings; enforce `ListLimits` again. |
| Retry interrupted calls. | Run bounded reads and the five looks. |
| Put no path in any error. | Check the report's consistency. |

Both columns check kind and limits on purpose. A check made twice by
independent code is the cheapest defense in depth this design has, and the
conformance suite tests each side separately (§12.2).

### 8.1 The porting boundary: what a new host must supply

The SPI is the whole of what a port has to write. It is kept this small on
purpose (D11): a new operating system, ours included, is supported by
implementing it, and by nothing else.

| # | A port supplies | Notes |
|---|---|---|
| P-1 | `DirNode::open_dir` | Child directory by one name, never through a redirect. |
| P-2 | `DirNode::open_file` | Child file by one name, for reading, never through a redirect, never blocking. |
| P-3 | `DirNode::metadata`, `FileNode::metadata` | Kind and size of the open object; id, name count and stamp if the host has them. |
| P-4 | `DirNode::name_metadata` | The same for a name, not followed. |
| P-5 | `DirNode::list` | The names in the directory. |
| P-6 | `DirNode::settle` | A directory read, or a no-op where the host has no half-done renames to wait for. |
| P-7 | `FileNode::read_at` | Bytes at an offset. |
| P-8 | Releasing the host object when a node is dropped. | `Drop`. |
| P-9 | A **mint function** of its own: whatever the host uses to name a starting directory, to a `Dir`. | A path, a preopened descriptor, a handle received at start. Not part of the core. |
| P-10 | A **`GuaranteeReport`**, computed at mint by the rules of §6.4. | Everything not known is Unknown. |
| P-11 | A harness for the conformance suite (§12.1), and a pass. | Without it the port is not qualified (§13.2). |

A port does **not** supply name validation, rights, masking, sorting, bounded
reads, the five looks, `require`, or error formatting: those are in `host-fs`
and are the same on every host. A port needs `core` and `alloc` only if its
host has no `std`; nothing in the SPI names a `std` type.

If a host cannot do one of P-1 to P-7 at all, the method returns
`Unsupported`, the guarantees that depend on it are Absent, and consumers
that need them are refused at construction.

## 9. Backends

For each: what it guarantees, what is unknown, and what it refuses. The
summary is §9.9.

### 9.1 Rules common to the native backends

- **Open by handle and one name, without following.** Never build a path
  from the root's path and open that.
- **Same volume, always.** Record the root's volume identity at mint. After
  every successful open, compare the child's. A difference closes the child
  and returns `CrossesVolume`. This is unconditional and gives
  `same-file-system`. It refuses more than strictly necessary (a btrfs
  subvolume has its own device number **[mem V6]**); that is fail-closed and
  documented.
- **Close on exec / not inheritable**, set atomically with the open.
- **No handle of the backend's own outlives the call** that needed it, apart
  from the ones returned.
- **The application's path is trusted**; everything beneath it is not.

### 9.2 Linux (and Android)

#### 9.2.1 The baseline needs nothing new

Because every open is one component from a directory descriptor, the whole
phase-1 contract needs only system calls that every Linux kernel in use has
had for many years **[mem V7]**. They are made **directly**, by number, with
no C library in between (§10.2):

| Need | Call | Since |
|---|---|---|
| Open relative, no follow | `openat` with `O_NOFOLLOW`, `O_DIRECTORY`, `O_CLOEXEC` | 2.6.16; `O_CLOEXEC` 2.6.23 |
| Ask the handle | `fstat` | always |
| Ask the name | `openat` with `O_PATH\|O_NOFOLLOW`, then `fstat` | `O_PATH` 2.6.39; `fstat` on it 3.6 |
| List, settle | `getdents64` | 2.4 |
| Read | `pread64` | always |
| Volume type | `fstatfs` | always |
| Kernel release | `uname` | always |

So `openat2` is **not** needed for containment here. With one component per
open, `O_NOFOLLOW` already means "no link is followed", and `Name` already
excludes `..`. This matters for D9: the contract works on old kernels and
under strict system-call filters without a weaker mode.

**Asking the name through `O_PATH`.** Opening the name with
`O_PATH|O_NOFOLLOW` gives a descriptor for the link itself if the name is a
link, and `fstat` on it is `lstat`'s answer. The backend then never declares
the layout of `struct stat`, which differs between architectures: it uses the
standard library's safe `File::metadata()` on a descriptor in both cases.
**[mem V8]** Where `O_PATH` is refused, fall back to `statx` with
`AT_SYMLINK_NOFOLLOW | AT_NO_AUTOMOUNT`, whose result has one layout on every
architecture; where that is refused too, `name_metadata` is `Unsupported`.

#### 9.2.2 Newer calls are optional improvements

| Call | Since | What it adds here | If missing |
|---|---|---|---|
| `openat2` with `RESOLVE_NO_XDEV \| RESOLVE_NO_SYMLINKS \| RESOLVE_NO_MAGICLINKS \| RESOLVE_BENEATH` | 5.6 **[mem V9]** | `RESOLVE_NO_XDEV` refuses **every** mount crossing, bind mounts of the same volume included. That is `no-mount-crossing`, which closes a gap SAFEX23 lists as not covered ("a file system mounted under the root is followed into"). **[repo]** The other flags repeat what the baseline already ensures. | `no-mount-crossing` is Unknown. The device comparison of §9.1 still runs. |
| `statx` | 4.11 **[mem V10]** | A kernel structure with one layout on every architecture, 64-bit times everywhere, and the mount id (5.8). The standard library already prefers it. Here it is the fallback for asking a name, and the source of the mount id. | The handle is asked through the standard library; no mount id. |
| Multigrain change times | 6.13 **[mem V11]** | A change time fine enough to tell two changes in one tick apart: `name-change-stamp-strict`. | `name-change-stamp-strict` is Absent; the stamp is coarse. |

#### 9.2.3 Detection, failing closed

At mint the backend decides, once, which calls it will use.

```text
 for each optional call (openat2, statx):
     try it once on the root handle, harmlessly
       success                  -> use it
       ENOSYS                   -> kernel too old, or a filter says so -> do not use it
       EPERM / EACCES           -> a filter (older container runtimes answer EPERM
                                   for calls they do not know) -> do not use it
       EINVAL / E2BIG           -> the kernel knows the call but not these flags -> do not use it
       anything else            -> do not use it
 "do not use it" never fails the mint. It only leaves a guarantee Unknown.
```

- A probe result is **never** read as "the property holds". It only selects
  a mechanism. An `EPERM` from a probe on a directory the backend just opened
  cannot be told from a filter, so it is treated as one.
- `openat2` may answer `EAGAIN` when it detects a rename or mount racing its
  resolution **[mem V9]**. The backend retries a small fixed number of times
  and then returns `Changed`.
- **A filter that kills.** Some filters end the process on an unknown call
  instead of returning an error. A probe would then kill the application.
  `LinuxRootOptions::probing` therefore has two values and **no default on
  Android**, where the application filter is of that kind **[mem V12]**:
  `Probe` (try the optional calls) and `BaselineOnly` (use only §9.2.1).
  `BaselineOnly` loses `no-mount-crossing` and nothing else.
- If a **baseline** call is refused at mint (for example `getdents64` under a
  filter), the operations that need it return `Unsupported` and the
  guarantees that need it are Absent. A consumer that required them is
  refused at construction, which is the point of D4.

#### 9.2.4 glibc, musl, bionic, or none

The contract must not depend on which C library is linked. It cannot,
because the Linux backend **does not call one**:

- every call in §9.2.1 and §9.2.2 is a raw system call made by number
  (§10.2). glibc, musl, bionic and a static binary with no C library behave
  identically, because none of them is on the path;
- every structure the kernel fills in is received as bytes and decoded by
  safe code with checked offsets (§10.6). The ones used (`linux_dirent64`,
  `statx`, `new_utsname`, and the first word of `statfs`) are the **kernel's**
  structures, not a C library's; the first three have one layout on every
  architecture **[mem V31]**;
- the error is the system call's own negative return value. No `errno`
  variable is read;
- the calls the standard library already makes safely (`fstat` through
  `File::metadata`, `pread` through `FileExt::read_at`, `close` through
  `OwnedFd`) are left to it. The standard library does link the platform's C
  library, as every Rust program on Linux does; this backend adds no call
  into it and no declaration of it.

#### 9.2.5 File systems: the allow-list

The backend reads the volume's type with `fstatfs` and the kernel release
with `uname`, and looks them up. Magic numbers are **[mem V14]**.

| File system | `link-count` | `stable-file-id` | `name-change-stamp` | `...-strict` | Notes |
|---|---|---|---|---|---|
| ext4 (`0xEF53`), xfs, btrfs, tmpfs, f2fs | Present | Present | Present | Present on 6.13 or later **if** the file system has multigrain times; else Absent **[mem V11]** | ext4 on Linux 6.18 is the one combination this repository has measured. **[repo]** The others are from memory and start as Unknown until checked. |
| overlayfs | Unknown | Unknown | Unknown | Unknown | Inode numbers and link counts can change on copy-up. **[mem V15]** Container root file systems are usually overlayfs, so this row matters. **Decision 4: overlayfs is qualified in P2** (V15 verified, the suite and the soak run on an overlay mount in CI, and the row is then set from what was found). Until that is done it stays Unknown and a consumer that needs link counts is refused there. |
| FAT, exFAT | Unknown | Unknown | Unknown | Unknown | Inode numbers are made up and the link count is constant. **[mem V16]** `no-hard-links` may in fact be Present; left Unknown until verified. |
| NFS, CIFS/SMB, 9p, FUSE of any kind, anything else | Unknown | Unknown | Unknown | Unknown | The answers belong to a server or a user-space program the backend cannot see. |

`dir-read-serialises-rename` is Present, with evidence `Qualified`, only for
an (architecture, kernel series, file-system type) tuple with a qualification
record that CI re-runs (decision 1). Today there is **one measurement**,
Linux 6.18 with ext4, made with the `rustix`-based loader. **[repo]** It is
not yet a record: it must be repeated with this backend (§20, P3), and it can
only become one on a kernel series that a CI job actually runs (§13.2).
Everywhere else the answer is Unknown. Upstream work to relax
directory locking could make it Absent on a future kernel; the soak is the
canary. **[repo]**

A kernel that reports an old release but carries newer features (enterprise
backports) is treated as old: guarantees stay Unknown or Absent. A sandbox
that reports a made-up release (gVisor, some compatibility layers) is
treated by what it reports; this is a residual risk, since a release string
is a claim (§19.2).

### 9.3 macOS

| Aspect | Position |
|---|---|
| Mechanism | `openat`, `O_NOFOLLOW`, `O_DIRECTORY`, `O_CLOEXEC`, `O_NONBLOCK`, `fstatat(AT_SYMLINK_NOFOLLOW)`, `fdopendir`/`readdir`, `fstatfs` (type by name, `f_fstypename`). **[mem V17]** All are functions of the system's own C library (`libSystem`), reached through this repository's own `extern "C"` declarations (§10.3); raw system calls are not a stable interface on macOS. **[mem V20]** |
| Present (APFS, HFS+ (Apple)) | `no-follow-open`, `handle-metadata`, `same-file-system`, `non-blocking-open`, `no-handle-inheritance`; `link-count` and `stable-file-id` **[mem V18]**. |
| Unknown | `name-change-stamp` and `-strict` (POSIX leaves it open whether a rename stamps the renamed file **[mem V19]**); `dir-read-serialises-rename` (the SafeX fix was measured on Linux only **[repo]**); `no-mount-crossing`; `name-exact` (the default volume folds case). |
| Absent | `no-symlinks`, `no-hard-links`, `immutable-snapshot`. |
| Consequence | `OneName` grade `Friction` can be proved; `Assured` cannot, until a soak qualifies it. That matches what the loader's README says of macOS today. **[repo]** |

### 9.4 FreeBSD, OpenBSD, NetBSD

| Aspect | Position |
|---|---|
| Mechanism | The same POSIX calls as macOS, from each system's own C library through our own `extern "C"` declarations (§10.3). OpenBSD requires system calls to come from its C library **[mem V20]**, so there is no alternative there. NetBSD and macOS rename `stat`-family symbols between versions; each declaration must name the right symbol for its system and architecture **[mem V21]**, and each is a row in a reviewed table that is **unverified** until run (§10.6). |
| Symlink refusal | `O_NOFOLLOW` on a link answers `EMLINK` on FreeBSD, `EFTYPE` on NetBSD, `ELOOP` on OpenBSD. **[mem V5]** All map to `SymlinkRefused` by the classification of §5.5. |
| FreeBSD extra | Capsicum can limit the rights of each descriptor in the kernel (`cap_rights_limit`), which would give `kernel-attenuation`. **[mem V3]** Optional, not in the first slice. |
| Present | `no-follow-open`, `handle-metadata`, `same-file-system`, `non-blocking-open`, `no-handle-inheritance`. |
| Unknown | Everything about link counts, ids, stamps and settling, on every file system, until someone runs the suite there. |
| Status | **Compile-only** (§14). A backend that has never run its conformance suite is not qualified, and its report MUST say Unknown for everything not true by construction. |

### 9.5 Windows

Everything in this section is **[mem V22]** unless marked.

| Aspect | Position |
|---|---|
| Declarations | Functions of `kernel32.dll` wherever a documented one exists, and exactly two from `ntdll.dll` (`NtCreateFile`, `RtlGetVersion`). Both DLLs are part of the operating system; the declarations are written here (§10.4). No `windows-sys`. |
| Relative open | `NtCreateFile` with `OBJECT_ATTRIBUTES.RootDirectory` set to the parent handle and `ObjectName` set to the one component. No Win32 path parsing takes place, so device names and trailing dots have no special meaning at this layer; N5 to N7 reject them anyway, for portability. |
| No follow | `FILE_OPEN_REPARSE_POINT` opens a reparse point itself instead of following it. The backend then reads the handle's attributes and **refuses anything with `FILE_ATTRIBUTE_REPARSE_POINT`**: symbolic links, junctions, volume mount points, and also cloud placeholders and other tagged files. Refusing all tags is deliberate; the repository's lesson on Windows loaders says to refuse links per component and to treat junctions as links. **[repo]** A consequence: files that a sync client has not downloaded are refused. That is accepted (decision 11): it fails closed. |
| Kind | `FILE_DIRECTORY_FILE` or `FILE_NON_DIRECTORY_FILE` at open; then the handle must be a disk file (`GetFileType`). |
| Sharing | Opened with read, write and delete sharing, so that the reader does not block other programs, and so that a rename while open behaves as on Unix. |
| Identity | `FILE_ID_INFO` (64-bit volume serial, 128-bit file id; Windows 8 and later), falling back to `BY_HANDLE_FILE_INFORMATION` (§10.8). Stable on NTFS and ReFS. **On FAT a file id can change over time**, so `stable-file-id` is Absent there. |
| Link count | `FILE_STANDARD_INFO.NumberOfLinks`. NTFS has hard links. The volume flag `FILE_SUPPORTS_HARD_LINKS` (from `GetVolumeInformationByHandleW`) says whether the volume can have them at all; where it is clear, `no-hard-links` is a candidate for Present. |
| Stamp | `FILE_BASIC_INFO.ChangeTime` exists on NTFS. Whether **every** link, unlink and rename moves it is not known here: `name-change-stamp` is Unknown. |
| Settle | One directory query on the handle. Whether it waits for a rename is Unknown. |
| Case and short names | Lookups fold case by default, and a volume may give files 8.3 aliases, so `ABCDEF~1.TXT` can open a file with a longer name. `name-exact` is therefore Unknown until the backend adds a check after the open (ask the handle for its normalised name, or ask the directory for the entry with that file id, and compare exactly). That check is specified in P7, not here. |
| Listing | `GetFileInformationByHandleEx` with `FileIdBothDirectoryInfo` **on the pinned handle** (the documented form of the directory query), validating each record's offset, length and UTF-16 name before use, as the repository's lesson on Windows enumeration requires. **[repo]** |
| Present | `no-follow-open`, `handle-metadata`, `same-file-system`, `no-mount-crossing` (mount points are reparse points and are refused), `non-blocking-open`, `no-handle-inheritance`; on NTFS and ReFS also `link-count`, `stable-file-id`. |
| Unknown | `name-change-stamp`, `-strict`, `dir-read-serialises-rename`, `name-exact`; everything on network redirectors. |
| Refuses | Every reparse point; alternate data streams (no `Name` contains `:`); non-disk objects. |

### 9.6 WASI

| Aspect | Position |
|---|---|
| Preview 1 mechanism | A preopened directory descriptor is the root. `path_open(dirfd, lookupflags, name, oflags, ...)` with the `SYMLINK_FOLLOW` flag **clear**, `fd_filestat_get`, `path_filestat_get`, `fd_readdir`, `fd_pread`. **[mem V23]** The interface is a frozen, small ABI, so the backend declares these imports itself (§10). |
| Minting | `host-fs-wasi::root_from_preopen(index or guest path)`. The runtime decided what is preopened; that is the application boundary of a WASI program. |
| Present | `no-follow-open` and `handle-metadata` (`Documented`: preview 1 specifies them; the runtime is trusted to implement them), `no-handle-inheritance` (there is no exec). |
| Unknown | **Everything that depends on the host behind the runtime**: `link-count`, `stable-file-id`, stamps, settling, `same-file-system`, `no-mount-crossing`, `non-blocking-open`, `name-exact`. The device, inode and link count a runtime reports are whatever it chooses to pass on; some runtimes pass the host's, others invent them. |
| Consequence | A consumer that needs any of those is refused by default. An application that knows its runtime and host may **assert** them (§6.1), and a consumer may choose to accept assertions. |
| Preview 2 | `wasi:filesystem` has `open-at` relative to a descriptor and, instead of device and inode, `is-same-object` and a metadata hash. **[mem V24]** It maps onto this contract, but binding it needs component-model tooling that is not an approved dependency. Decision 7: this backend declares the preview 1 imports itself, and a native preview 2 backend comes later. Until then a preview 2 host is reached through its preview 1 adapter. |

### 9.7 Browser: OPFS and the File System Access API

Everything about browser behaviour here is **[mem V25]**.

**What the platform offers.** The origin private file system (OPFS) gives a
directory handle from `navigator.storage.getDirectory()`. Getting a child
handle, listing, and creating a sync access handle all return **promises**.
Only the sync access handle's own `read`, `getSize` and `close` are
synchronous, and it exists only in a dedicated worker.

**The problem.** The interface is synchronous (D3). WebAssembly cannot wait
for a promise. So "run in a worker and use sync access handles" is not
enough by itself: the *opens* are still asynchronous.

**Two modes.** The backend offers both; an application picks one at mint.

| | **Snapshot mode** (first; recommended) | **Live mode** (later) |
|---|---|---|
| How | Before the synchronous consumer starts, asynchronous glue walks the granted directory, within explicit budgets, and copies names and file bytes into an in-memory tree. The `Dir` handed to the consumer reads that tree. | The consumer runs in worker A. A second worker B makes the asynchronous OPFS calls. A blocks on `Atomics.wait` over a `SharedArrayBuffer` until B posts the answer. |
| Needs | Nothing special. Works on the main thread too. | Cross-origin isolation (COOP and COEP headers) for `SharedArrayBuffer`; two workers; never the main thread. Refused at mint, with a clear error, if the page is not isolated. |
| Limits | Stale after the walk. Memory: bounded by `max_files`, `max_total_bytes`, `max_depth`; exceeding one fails the mint (`SnapshotTooLarge`), it never truncates. | Every call crosses workers. Another tab of the same origin can change the tree between calls. Sync access handles may lock the file against other users. |
| Guarantees | `immutable-snapshot`, `no-symlinks`, `no-hard-links`, `stable-file-id` (ids are snapshot node numbers), `name-exact`, `same-file-system`, `no-mount-crossing`, `non-blocking-open`, `no-handle-inheritance`: all Present by `Construction`. | `no-symlinks`, `no-hard-links` Present (`Documented`: OPFS has no way to make either). `stable-file-id` Unknown (the platform offers only an asynchronous `isSameEntry`). `dir-read-serialises-rename` Unknown. |

- **Snapshot mode makes the synchronous contract easy and is strictly
  stronger for a reader**: after the mint there is no writer to race.
  The SafeX loader's modules are small and few, so this is the mode P5
  delivers. The in-memory tree is `host-fs-memory` (§9.8), the same
  production crate an application uses for embedded trees.
- **How the tree gets from JavaScript to Rust, with no binding crate (D10).**
  `host-fs-browser` is two things: a small hand-written JavaScript module
  that walks the directory and writes the result as **one byte buffer** in a
  format this crate defines (a length-prefixed list of names and file
  contents); and safe Rust that decodes such a buffer, with every length
  checked against the budgets, into a `host-fs-memory` tree. The crate
  declares **no imports and no exports**: the application already owns the
  boundary between its JavaScript and its WebAssembly, and hands the buffer
  across it however it does everything else. So the crate uses no
  `wasm-bindgen` or `js-sys`, and has no `unsafe`.
- **A user-picked directory** (the File System Access API's directory
  picker) is a real directory on the user's disk. Hard links there are
  possible and invisible to the page, so in live mode `no-hard-links` and
  `link-count` are both Unknown. In snapshot mode the copy is immutable, but
  the copy may contain a file that was a hard link to something outside the
  picked directory; that is the user's own choice of directory, and is
  recorded as a limit, not hidden.
- **Other JavaScript suspension mechanisms** (JSPI, Asyncify) could give a
  third mode. They need toolchain support that is not approved; out of scope.
- **Quota.** Reading never fails for quota. The browser may evict OPFS data
  unless the origin asked for persistence; a snapshot is unaffected after the
  mint. Write-time quota errors belong to phase 6.
- **Live mode is a separate, later slice.** It needs the WebAssembly module
  to call JavaScript, which means hand-declared imports (a small `unsafe`
  `sys` module, as in `host-fs-wasi`) and a hand-written glue module.
  JavaScript handles cannot move between threads, while the SPI requires
  `Send + Sync`; live mode would keep them in a thread-local table and put
  only an index in its nodes. None of that is specified here.

### 9.8 The in-memory backend and the fake

Two crates (decision 8), both safe Rust, both deterministic.

**`host-fs-memory`** is production code. It is `no_std` with `alloc`. A tree
of directories and files is built once, through a builder with explicit
budgets, and then **frozen**; roots are minted from the frozen tree.

- It has no symbolic links, no hard links, and no way to change after the
  freeze. So it reports, by `Construction`: `immutable-snapshot`,
  `no-symlinks`, `no-hard-links`, `stable-file-id`, `link-count` (always 1),
  `name-exact`, `same-file-system`, `no-mount-crossing`,
  `non-blocking-open`, `no-handle-inheritance`, and with them (vacuously)
  the stamp and settle guarantees.
- Being immutable, it needs no lock, which is what lets it be `Sync`,
  `no_std` and free of `unsafe` at once.
- Uses: modules embedded in a program; the browser snapshot (§9.7); an early
  boot file system on our own OS (§9.10); any test that needs a plain tree.

**`host-fs-fake`** is test-only and uses `std`. §11 specifies it. It has its
own **mutable** tree with symbolic links and hard links, a fault plan and a
trace. Its default profile answers **Present by `Construction`** for every
guarantee except `no-symlinks`, `no-hard-links` and `immutable-snapshot`,
which are Absent, because it has links precisely so that their refusal can be
tested. A test can give it any other profile (§11.2).

### 9.9 Summary

P = Present, A = Absent, U = Unknown, as designed. Letters in the native and
browser-live columns rest on **[mem]** items and become claims only when the
backend is qualified (§13).

| Guarantee | Linux, allow-listed fs | Linux, other fs | macOS APFS | BSDs | Windows NTFS | Windows FAT | WASI p1 | Browser snapshot | Browser live (OPFS) | Fake (default) | Memory | Own OS (sketch, §9.10) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| `no-follow-open` | P | P | P | P | P | P | P | P | P | P | P | P |
| `handle-metadata` | P | P | P | P | P | P | P | P | U | P | P | P |
| `no-symlinks` | A | U | A | U | A | U | U | P | P | A | P | P or A, by design |
| `no-hard-links` | A | U | A | U | A | U | U | P | P | A | P | P or A, by design |
| `link-count` | P | U | P | U | P | U | U | P (always 1) | P (always 1) | P | P (always 1) | P |
| `stable-file-id` | P | U | P | U | P | A | U | P | U | P | P | P |
| `name-change-stamp` | P | U | U | U | U | U | U | P (vacuous) | A | P | P (vacuous) | P |
| `name-change-stamp-strict` | P on 6.13+, else A | U | U | U | U | U | U | P (vacuous) | A | P | P (vacuous) | P |
| `dir-read-serialises-rename` | P only with a record, else U | U | U | U | U | U | U | P (vacuous) | U | P | P (vacuous) | P |
| `same-file-system` | P | P | P | P | P | P | U | P | P | P | P | P |
| `no-mount-crossing` | P with `openat2`, else U | same | U | U | P | P | U | P | P | P | P | P |
| `name-exact` | U | U | U | U | U until P7's check | U | U | P | U | P | P | P |
| `non-blocking-open` | P | P | P | P | P | P | U | P | P | P | P | P |
| `immutable-snapshot` | A | A | A | A | A | A | A | P | A | A | P | A |
| `no-handle-inheritance` | P | P | P | P | P | P | P | P | P | P | P | P |
| `kernel-attenuation` | A | A | A | U (FreeBSD: P if Capsicum is used) | A | A | U | A | A | A | A | P |

### 9.10 A new operating system, ours included

D11 asks that an operating system built in this repository
([VOS00](VOS00-verified-os-program.md)) be supported "without any issues".
This section is a **sketch and an intention**. VOS has no file-system
interface yet: VOS04 says a file system is "a subsystem with its own server
spine" whose leaves are `dir`, `extent`, `bcache` and `fdtable`, and lists it
with no backlog row. **[repo]** Nothing below is decided by the VOS program.

#### 9.10.1 Why this interface already fits

| The core assumes | And does **not** assume |
|---|---|
| Objects reached through handles; children found by one name. | Paths, a root directory, a working directory, `..`. |
| Two kinds of object a consumer may open: directories and regular files. | Devices, FIFOs, sockets, permissions bits, owners. |
| Optional facts about an object: an identity, a count of names, a change stamp. Each may be absent (§5.2). | Inodes, device numbers, `ctime`, `errno`. |
| Names are Unicode text within N1 to N8. | Any byte encoding, case rule or separator of the host's own. |
| `core` and `alloc`. | `std`, a C library, threads, a clock. |

So a host need not look like Unix to implement §8.1. A host that is *better*
than Unix for this purpose can say so in its report, and consumers get the
stronger claim with no change.

#### 9.10.2 What our kernel interface would need to expose

For a backend, `host-fs-vos`, to report every guarantee as Present by
`Construction`, the file-system server's interface needs these properties.
Each is a requirement on a future VOS contract, stated here so that it can be
designed in rather than probed for.

| # | The interface offers | Gives the guarantee |
|---|---|---|
| K-1 | **Handle-only access.** Every operation takes a handle the caller already holds. There is no call that takes a path, no global root, and no working directory. A program starts with exactly the handles its parent gave it. | No ambient authority at all: §4.5's "only the application mints a root" becomes a kernel fact. `no-handle-inheritance`. |
| K-2 | **Lookup by one name**: (directory handle, one name) to a new handle. No multi-component resolution in the server. | `no-follow-open` trivially, if there is nothing to follow (K-6). |
| K-3 | **Rights on the handle, held in the kernel's capability table**, and a "derive a weaker handle" operation. A derived handle's rights are a subset of its parent's. | `kernel-attenuation`: §4.3's rights stop being library-enforced. |
| K-4 | **A stable object identity** readable from a handle: never reused while any handle to the object exists (for example an object number plus a generation). | `stable-file-id`. |
| K-5 | **A name-change counter** per object, readable from a handle, incremented by the server on every link, unlink and rename of that object. | `name-change-stamp-strict`, with no clock involved. |
| K-6 | **A decision about links.** Either the file system has no hard links and no redirecting objects at all, or it has them and reports an exact name count. | `no-hard-links` and `no-symlinks`, or `link-count`. The first choice makes §7's five looks unnecessary. |
| K-7 | **Name changes are atomic to every observer**: the server applies a rename as one step of its own state machine, so no lookup or metadata call can see it half done. | `dir-read-serialises-rename`; `settle` is a no-op. |
| K-8 | **One volume per root handle**, or an explicit "is a mount boundary" answer on lookup. | `same-file-system`, `no-mount-crossing`. |
| K-9 | **Exact name matching** in lookup: no case folding, no normalisation, no aliases. Ideally the server accepts exactly the names N1 to N8 accept. | `name-exact`. |
| K-10 | Lookup and open **never wait** on anything but the server's own bounded work. | `non-blocking-open`. |

With K-1 to K-10 this would be the **strongest backend**: every guarantee
Present by `Construction`, attenuation enforced by the kernel, and the SafeX
loader's `HostileWriter` mode satisfied on the short path. The properties are
ordinary ones for a capability system (VOS00's rung L12 is "capabilities,
proofs, partitioning" **[repo]**); the point of listing them is that an
interface designed without them would land in the "Unknown" columns of §9.9
like any other host.

#### 9.10.3 The backend, sketched

```text
 host-fs-vos  (#![no_std], alloc; unsafe only in `sys`: the system-call stub)

   mint     root_from_startup_handle(h) -> Dir      // P-9: no path exists to open
   P-1,P-2  sys::lookup(dir_handle, name, wanted_kind, rights) -> handle
   P-3      sys::describe(handle) -> { kind, size, object_id, names, changes }
   P-4      sys::describe_name(dir_handle, name) -> the same, not opened
   P-5      sys::enumerate(dir_handle, cursor) -> names
   P-6      settle = Ok(())                          // K-7: nothing to wait for
   P-7      sys::read(handle, offset, len) -> bytes
   P-8      Drop -> sys::release(handle)
   P-10     report = fixed table: all Present by Construction (given K-1..K-10)
```

Before the file-system server exists, a VOS image can already satisfy
consumers with `host-fs-memory` (§9.8): a frozen tree linked into the image.
It needs no system call and no `unsafe`.

#### 9.10.4 One contract, not two

In VOS02's terms **[repo]** an interface has one **contract package** that
owns its text, and implementations of a declared kind (`production`,
`reference`, `any`) that carry its obligations. The intention here
(**[design]**, for the VOS program to accept or change) is:

| VOS02 role | In this design |
|---|---|
| The file-system server's client-side contract | The operation table of §5.1, the error kinds of §5.5 and the guarantee definitions of §6.2. The VOS contract package for the file-system server would **cite or generate from** these, not restate them. |
| Obligations every implementation carries | The conformance cases of §12, which are data. K-1 to K-10 are the safety-tier obligations of an implementation that claims the corresponding guarantees. |
| `production` implementation | The VOS file-system server, with `host-fs-vos` as its thin client stub. |
| A second `production` implementation | `host-fs-memory`, when a frozen tree is linked into an image. |
| `reference` implementation | `host-fs-fake`: a deterministic model for tests and monitors. Like VOS02's `reference` and `any` kinds, it must never ship in an image. |
| Leaves | `fdtable` (handle to object) is where K-1, K-3 and K-4 live; `dir` (name to object) is where K-2, K-6, K-7 and K-9 live. |

Two honest limits. First, `host-fs` itself is **not** a VOS kernel component:
VOS01's shape rules forbid a heap and `dyn` in kernel-class code **[repo]**,
and `host-fs` uses both. It is a user-level library on that OS, as on every
other. Second, VOS02's digest-equality tooling works on Warrant text, and
this contract is not written in Warrant; §17 records that gap.

## 10. Reaching each host without a binding crate

### 10.1 The rule

D10 and D12: **this design adds no third-party crate at all.** Not `libc`,
not `windows-sys`, not `rustix`, not `wasi`, not `wasm-bindgen`. The first
draft of this document recommended the `libc` crate; that recommendation is
withdrawn.

What a backend may use is **what ships with the operating system itself**,
through declarations written and maintained in this repository, plus the
Rust standard library, which is part of the toolchain. Linking a library
that is part of the OS is not a dependency in B06's sense: nothing is
downloaded, pinned or audited that the OS vendor did not already put on the
machine.

For each host, the backend talks to the boundary the vendor keeps stable:

| Host | The stable boundary | Why that one |
|---|---|---|
| Linux, Android | **The system-call interface**, called directly. | The kernel's policy is not to break user space; system-call numbers and argument layouts do not change once released. **[mem V31]** No C library is involved, so glibc, musl and bionic cannot differ. |
| macOS | **`libSystem`**, the system's own C library. | Apple does not keep raw system-call numbers stable; the library is the supported interface. **[mem V20]** |
| FreeBSD, NetBSD, OpenBSD | **The base system's C library.** | The same reason; OpenBSD goes further and permits system calls only from its C library's own call sites. **[mem V20]** |
| Windows | **`kernel32.dll`**'s documented functions, and **`ntdll.dll`** for the two things only it offers (§10.4). | The documented Win32 surface is the one Microsoft keeps compatible. |
| WASI | **The preview 1 imports.** | A frozen, published ABI. |
| Browser | **Nothing imported.** | The application passes a byte buffer (§9.7). |
| Our own OS | **Its system-call interface**, as its contract defines it (§9.10). | We own both sides. |

The standard library is used wherever it already performs an operation
safely, because every such use is a layout we do not have to write: owning
and closing a handle (`OwnedFd`, `OwnedHandle`), asking an open handle for
its metadata (`File::metadata`), and reading at an offset (`FileExt`).

### 10.2 Linux: raw system calls

Two ways to reach the Linux kernel without a crate:

| | **Raw system calls** | **Our own `extern "C"` against the system's C library** |
|---|---|---|
| What must be right | One small assembly stub per architecture; a table of system-call numbers and flag values per architecture. | A declaration per function **per C library**, with the right symbol (`fstatat` is `__fxstatat` in older glibc, has 64-bit variants on 32-bit targets, and so on **[mem V21]**), and the C library's structure layouts per (architecture, C library, time width). |
| glibc versus musl versus bionic | Cannot differ: none is called. | Must be handled case by case. |
| Structures | The **kernel's**. Those needed here have one layout on every architecture, except the first word of `statfs` (§9.2.4). | The **C library's**, which vary more. |
| Stability | The kernel's stated policy. | Each C library's own, plus symbol versioning. |
| Error reporting | The return value. | A thread-local `errno` whose location function differs per C library (the standard library can read it). |
| Works with no C library | Yes. | No. |
| Seen by `LD_PRELOAD` tools | No. Interposing sandboxes and tracers built on symbol interposition do not see these calls. (`seccomp`, `ptrace` and `strace` do.) | Yes. |

**Recommendation: raw system calls.** They are the boundary Linux itself
keeps stable, they make the C library irrelevant (D9), and they need fewer
and simpler tables. No strong reason against them was found. The one thing
to say plainly: the process still links a C library, because the Rust
standard library does. "No C library" is true of this backend's own calls,
not of the program. The vDSO is not involved; no file-system call is served
from it.

**The stub.** One function per architecture, in the backend's `sys` module,
written with `core::arch::asm!`. Everything else in the backend calls it.

```text
 fn syscall6(nr, a0, a1, a2, a3, a4, a5) -> Result<usize, i32>

 x86_64:   instruction `syscall`;  number in rax;  arguments rdi rsi rdx r10 r8 r9;
           result in rax;  rcx and r11 are overwritten by the kernel
 aarch64:  instruction `svc 0`;    number in x8;   arguments x0 x1 x2 x3 x4 x5;
           result in x0
 both:     a result r with  -4095 <= r <= -1  (as a signed word) is an error,
           and the error number is -r;  anything else is the value
```

All of that is **[mem V31]**. `EINTR` is retried by the caller of the stub.

**Architectures.** `x86_64` and `aarch64` first. `riscv64` next: it uses the
same generic system-call table as `aarch64` **[mem V31]**. 32-bit targets
(`x86`, `arm`) are later, table-only work (§10.9). On an architecture with no
table the crate fails to compile, with `compile_error!` naming the missing
table; it never falls back to another architecture's numbers.

**The tables.** One checked-in module per architecture (§10.7 gives the
format). The first slice needs these entries; every value is **[mem V31]**
and is `Unverified` until §10.6 has checked it:

| Item | `x86_64` | `aarch64` |
|---|---|---|
| `openat` | 257 | 56 |
| `getdents64` | 217 | 61 |
| `fstatfs` | 138 | 44 |
| `uname` | 63 | 160 |
| `statx` | 332 | 291 |
| `openat2` | 437 | 437 |
| `O_RDONLY`, `O_NOCTTY`, `O_NONBLOCK` (octal) | 0, 0400, 04000 | the same |
| `O_DIRECTORY` (octal) | 0200000 | 040000 |
| `O_NOFOLLOW` (octal) | 0400000 | 0100000 |
| `O_CLOEXEC`, `O_PATH` (octal) | 02000000, 010000000 | the same |
| `AT_SYMLINK_NOFOLLOW`, `AT_NO_AUTOMOUNT`, `AT_EMPTY_PATH` | 0x100, 0x800, 0x1000 | the same |
| `RESOLVE_NO_XDEV`, `_NO_MAGICLINKS`, `_NO_SYMLINKS`, `_BENEATH` | 0x01, 0x02, 0x04, 0x08 | the same |
| Error numbers used: `ENOENT` 2, `EINTR` 4, `EIO` 5, `EAGAIN` 11, `ENOMEM` 12, `EACCES` 13, `EXDEV` 18, `ENOTDIR` 20, `EISDIR` 21, `EINVAL` 22, `ENFILE` 23, `EMFILE` 24, `ENAMETOOLONG` 36, `ENOSYS` 38, `ELOOP` 40, `EPERM` 1, `E2BIG` 7 | as listed | the same |

Note the two flags that **differ between the two architectures**. A table
copied from one to the other would open links as directories. This is the
kind of error §10.6 exists to catch.

Structures the kernel fills in are received as bytes and decoded by offset
(§10.6): `linux_dirent64` (inode 8 bytes, offset 8, record length 2, type 1,
then the name), `statx` (256 bytes), `new_utsname` (six fields of 65 bytes),
and `statfs` (only its first machine word, the type). **[mem V31]** The one
structure passed **in** is `open_how` for `openat2`: three 64-bit integers.

### 10.3 macOS and the BSDs: the system's C library, declared here

The backend `host-fs-posix` declares, in its `sys` module, only the functions
it calls. The whole list:

| Function | For | Care needed **[mem V32]** |
|---|---|---|
| `openat` | P-1, P-2, the second open for listing | It is **variadic** in C (`int openat(int, const char *, int, ...)`). It MUST be declared variadic here too: on Apple's 64-bit ARM ABI variadic arguments are passed differently from fixed ones, so a three-argument non-variadic declaration is a different calling convention. The mode argument is never passed, because nothing is created. |
| `fstatat` | P-4 | Symbol name and `struct stat` layout per system and architecture: `fstatat$INODE64` on Intel macOS, plain `fstatat` on ARM macOS, versioned names on NetBSD. |
| `fdopendir`, `readdir`, `closedir` | P-5, P-6 | `readdir$INODE64` on Intel macOS; `struct dirent` layout per system. `fdopendir` takes ownership of the descriptor, so it is given the second open, never the handle's own. |
| `fstatfs` | the volume's type name | `struct statfs` layout; `fstatfs$INODE64` on Intel macOS; NetBSD uses `fstatvfs`. |
| `sysctlbyname` (macOS, FreeBSD) or `uname` (others) | the OS version (§10.7) | |

`fstat`, `pread`, `close` and reading `errno` are left to the standard
library. Constants (`O_NOFOLLOW`, `O_DIRECTORY`, `O_CLOEXEC`, `O_NONBLOCK`,
`O_NOCTTY`, `AT_SYMLINK_NOFOLLOW`, the error numbers) are **different on each
of these systems** and from Linux; each system and architecture has its own
table.

### 10.4 Windows: `kernel32` where it can, `ntdll` where it must

The question is which boundary to lock to, per operation. `kernel32`'s
functions are documented and kept compatible; `ntdll`'s `Nt*` functions are
the layer beneath, less formally promised. Everything here is **[mem V33]**.

| Operation | `kernel32` offers | Decision |
|---|---|---|
| Open a child **by one name, relative to a directory handle** | Nothing. `CreateFileW` takes a path; `OpenFileById` takes an id, not a name. | **`ntdll`: `NtCreateFile`** with `RootDirectory`. There is no alternative that keeps §4's model. It has existed with this shape since the first Windows NT, it is documented (with the caveat that it is a lower-level interface), and the Rust standard library relies on it too. |
| Metadata of an open handle | `GetFileInformationByHandleEx` (`FileStandardInfo`, `FileBasicInfo`, `FileAttributeTagInfo`, `FileIdInfo`), `GetFileInformationByHandle`, `GetFileType`. | **`kernel32`.** |
| List a directory handle | `GetFileInformationByHandleEx` with `FileIdBothDirectoryInfo`. | **`kernel32`.** |
| Volume type and flags | `GetVolumeInformationByHandleW`. | **`kernel32`.** |
| Read at an offset; close | (the standard library) | **Standard library.** |
| The true OS version | `GetVersionExW` exists but reports a compatibility version to programs without a manifest. | **`ntdll`: `RtlGetVersion`**, which reports the real one. |

**Recommendation: `kernel32` is the locked boundary; `ntdll` is used for
exactly two functions**, `NtCreateFile` and `RtlGetVersion`. `NTSTATUS`
values from `NtCreateFile` are mapped to `ErrorKind` by a table of our own
(a dozen values).

Declarations are `extern "system"` blocks with `#[link(name = "kernel32")]`
and `#[link(name = "ntdll")]`. Whether to use the `raw-dylib` link kind, so
that no import library is needed at build time, is to be confirmed (V33).
Structures passed **in** (`UNICODE_STRING`, `OBJECT_ATTRIBUTES`) are declared
`#[repr(C)]` and are small; structures filled **in by the system** are
received as bytes and decoded by offset (§10.6).

### 10.5 WASI, the browser, our own OS

- **WASI**: `#[link(wasm_import_module = "wasi_snapshot_preview1")]` and an
  `extern "C"` block with the five imports of §9.6. The ABI is fixed, so
  there is one table and no version dimension. (Decision 7.)
- **Browser**: no imports, no table (§9.7).
- **Our own OS**: one more backend with one more table, written from the
  kernel's own contract instead of from someone else's headers. Nothing in
  the core, the tables' format, the tiers or the repair process treats it
  specially (D12).

### 10.6 How a hand-written number or layout is verified

With no binding crate there is no oracle to copy from. Every number is ours
to get right, so every number has a stated way of being checked.

**First, a design rule that removes most of the danger. [design]** A wrong
structure layout normally corrupts memory. Here it cannot:

- Everything the host **fills in** is received into a plain byte buffer, at
  least twice the documented size of the structure, and is decoded by **safe
  code** that reads fields at offsets taken from the table, with every
  offset and length bounds-checked. No host-filled structure is ever a
  `#[repr(C)]` Rust type.
- So a wrong offset gives a wrong *value*, which the checks below catch. It
  cannot give undefined behaviour.
- Only structures passed **to** the host must be exact Rust types. There are
  three (`open_how`, `UNICODE_STRING`, `OBJECT_ATTRIBUTES`), all small.

**Then, five methods.** Each table entry records which of them has confirmed
it.

| # | Method | What it confirms | Where it can run |
|---|---|---|---|
| M1 | **Behaviour.** The conformance suite. A wrong `O_NOFOLLOW` follows a link (C3 fails); a wrong `O_DIRECTORY` opens a file as a directory (C2); a wrong `O_NONBLOCK` hangs on a FIFO (C5, under a time limit); a wrong `O_CLOEXEC` leaks to a child (C13); a wrong system-call number does something else entirely. | Flags, call numbers, symbols, calling convention. | Any target the suite runs on. |
| M2 | **Differential against the standard library.** In tests, ask the same question both ways and compare: our decoded identity, name count, size, kind and change time for a name against `std::fs::symlink_metadata`; our listing against `std::fs::read_dir`; our kernel release against what the standard library reads from `/proc/sys/kernel/osrelease`. The standard library is part of the toolchain, not a crate we add, and it is used only as a test oracle. | Field offsets and widths in host-filled structures; record parsing. | Any target with `std` that the tests run on. |
| M3 | **Read-back.** On Linux, `/proc/self/fdinfo/<n>` shows the flags the kernel recorded for a descriptor, in octal. **[mem V36]** A test opens with each flag and reads back what the kernel understood. | Each open flag, on the running architecture. | Linux targets that run. |
| M4 | **Sentinel.** Before a call, the receiving buffer is filled with a pattern. Afterwards, the bytes past the documented size must be untouched, and the host must have written within it. | Documented sizes; that the host does not write more than the table says. | Any target that runs. Cheap enough to keep on in production for the C-library and Windows backends. |
| M5 | **Self-consistency, always on.** Every decode checks what it can: a directory record's length lies within the buffer and covers its header; a name ends inside its record; a version string is ASCII and terminated; `statx` set the bits that were asked for. A failure is an `Io` error or an Unknown guarantee, never a guess. | That a mis-decoded answer does not pass silently. | Everywhere, in production. |

**For a target nothing in CI can run** (M1 to M4 impossible): the entry is
written from a primary source (the kernel's or system's own header at a
named release, or the vendor's reference page), cites it, and has status
`Unverified`. Consequences, which fail closed:

- a backend running on a table with **any** `Unverified` entry reports every
  guarantee that depends on that entry as **Unknown**;
- such a target cannot be qualified (§13.2);
- the first time someone runs the suite there, M1 to M4 either promote the
  entries or produce the corrections.

### 10.7 The support matrix: one table per OS version, locked in place

D12 asks to "directly talk to OS versions and lock that in place". This is
the lock.

**What is checked in.** For each backend, a set of **ABI tables**, one per
(operating system, architecture, version range). They are Rust `static`
data in the backend crate (no build script, no parser), so tests and the
backend itself can read them:

```text
 table   = os , architecture , first_version , confirmed_through , entries
 entry   = item , kind , value , provenance , status
 kind    = call_number | symbol | constant | error_number | size | offset
 provenance
         = header   { file , release }           -- e.g. the kernel's own header at a tag
         | document { title , section }          -- the vendor's reference
         | observed { method M1..M4 , host , date , run }
 status  = Unverified          -- written from a source; never run
         | Reviewed            -- two independent sources agree; never run
         | Observed            -- confirmed by M1..M4 on a matching host in CI
```

- A table covers a **range** of versions because most entries never change:
  one Linux `x86_64` table spans every kernel, with `first_version` on the
  entries that arrived later (`openat2`: 5.6). A new table is cut only where
  something actually differs.
- `confirmed_through` is the newest version on which CI has run the checks.
- The **guarantee allow-list** (§9) is keyed the same way and lives beside
  the ABI tables: (OS, version range, file-system type) to answers.
- A table entry is changed only by the process of §13.3.

**Detecting the running version**, with no crate **[mem V34]**:

| Host | Asked how | Gives |
|---|---|---|
| Linux, Android | the `uname` system call | release `major.minor.patch` |
| macOS | `sysctlbyname("kern.osrelease")` | the Darwin version, which maps to a macOS version |
| FreeBSD | `sysctlbyname("kern.osreldate")` | a number encoding the release |
| NetBSD, OpenBSD | `uname` from the C library | release |
| Windows | `RtlGetVersion` | major, minor, build |
| WASI, browser | (nothing to ask) | one fixed table |
| Our own OS | a version call in its own contract | its version |

The backend asks **once, at mint**, and picks the table whose range contains
the answer. An answer that cannot be parsed is treated as "older than
supported".

**A version newer than every table.** Three choices:

| Choice | Effect |
|---|---|
| Refuse | Every operating-system update breaks every program until a table is added. Safe, and unusable on rolling distributions. |
| Use the newest table as if confirmed | Works, and silently claims what nobody checked. |
| **Use the newest table; keep only what the vendor's stability promise covers** | Works; claims shrink to what is promised. |

**Recommendation: the third, with refusal available.** On a version past
`confirmed_through`:

- **mechanisms** continue, from the newest table. That is exactly the
  compatibility each vendor promises at the boundary chosen in §10.1;
- guarantees with evidence **`Qualified` become Unknown**. They were only ever
  true of the exact recorded tuple (decision 1);
- guarantees with evidence **`Documented` stay Present**, because their basis
  is the published interface and not our observation;
- the report says so: `GuaranteeReport::host_confirmed()` is false, and the
  note of each answer names the newest confirmed version;
- a consumer or application that wants refusal instead gets it:
  `require` has a variant that also demands a confirmed host, and each
  backend's options have `NewerHost::Refuse`.

So where security depends on an observed property, a newer host fails
closed; where it depends on a documented one, it keeps working. Whether
`Documented` should also be dropped on an unconfirmed host is open question
2 (§22).

**A version older than the oldest table: refuse.** The mint fails with
`RootError::HostTooOld { found, minimum }`, whose message names both. There
is no "try anyway".

### 10.8 Old systems that lack a primitive

Going back in time, primitives disappear. For each, the answer is exactly
one of: **a guarantee reported Absent**, **a fallback that is never used to
support a guarantee**, or **refusal**. Never a silent pretence. Dates are
**[mem V38]**.

| Host lacks | Since when it exists | What the backend does |
|---|---|---|
| Linux: `openat2` | 5.6 | `no-mount-crossing` Unknown. Nothing else changes (§9.2.2). |
| Linux: `statx` | 4.11 | The standard library's `fstat`; no mount id. |
| Linux: `fstat` on an `O_PATH` descriptor | 3.6 | `name_metadata` uses `fstatat` with the kernel's per-architecture `stat` layout, from a table. Until that table exists for the architecture: `name_metadata` is `Unsupported`, one-name open cannot be proved, and consumers that need it are refused. |
| Linux: `O_CLOEXEC` | 2.6.23 | The flag would have to be set by a second call after the open, which races with a `fork` in another thread. `no-handle-inheritance` is **Absent**. |
| Linux: `openat` | 2.6.16 | **Refuse** (`HostTooOld`). |
| macOS: `openat`, `fstatat` | 10.10 | **Refuse.** |
| Windows: `FileIdInfo` (128-bit ids) | Windows 8 | Use `GetFileInformationByHandle`'s 64-bit index and 32-bit serial. `stable-file-id` stays Present on NTFS and becomes Unknown on any file system whose ids need more than 64 bits. |
| Windows: `GetFileInformationByHandleEx`, `GetVolumeInformationByHandleW` | Vista | The `ntdll` equivalents (`NtQueryInformationFile`, `NtQueryDirectoryFile`, `NtQueryVolumeInformationFile`) from a Tier 3 table. Until it exists: **refuse**. |
| Any host: no way to open relative to a handle | | **Refuse.** |

**Why not emulate a relative open.** The classic emulation is to change the
working directory to the handle (`fchdir`), open a relative path, and change
back. The working directory is **process-global**: another thread opening a
relative path at that moment opens the wrong file, and a failure half way
leaves the whole process somewhere unexpected. The other emulation, building
a path such as `/proc/self/fd/N/name`, resolves a path and can be raced.
Neither gives `no-follow-open`. Neither is offered, not even as a labelled
weak mode: a backend that cannot open relative to a handle does not exist.

**A floor we do not control.** The Rust toolchain has its own minimum
versions per target, and the backends use the standard library. From memory
**[mem V35]**: Linux kernel 3.2 and glibc 2.17 for the common Linux targets,
macOS 10.12 on Intel and 11 on ARM, Windows 10 for the common Windows
targets (Windows 7 only through separate lower-tier targets). "The oldest
OSes possible" is therefore bounded, for a `std` backend, by what the
toolchain can build for. Going below that floor means a backend that does not
use `std` (the Linux backend can do this: it would add `close`, `pread64` and
`fstat` to its own table) or a lower-tier or older toolchain. That is open
question 5.

### 10.9 Tiers and the roadmap

| Tier | Meaning | What may be claimed |
|---|---|---|
| **1** | The conformance suite, the ABI checks M1 to M4 and the smoke soak run in this repository's CI, natively, on a schedule. | Tables `Observed`; guarantees as the allow-list says; tuples can be qualified. |
| **2** | They run somewhere repeatable but not natively in hosted CI: under a system-call filter, in an emulated machine, or on demand. | Tables `Observed` for what was run. `Qualified` evidence only if the run is scheduled. |
| **3** | Compile-only or table-only. | Tables `Unverified` or `Reviewed`. Every guarantee that rests on them is Unknown. |

**First list (P2): the popular, current systems.**

| System | Architectures | Tier | Proposed minimum version |
|---|---|---|---|
| Linux | `x86_64`, `aarch64` | 1 for the kernels CI runners actually run; 2 for other maintained long-term kernels | **4.19** claimed; hard floor **3.6** (below it `name_metadata` is unsupported until a table exists) |
| macOS | `aarch64`, `x86_64` | 1 | **11** |
| Windows 10 and 11 | `x86_64` | 1 | **Windows 10, version 1809** |

Hosted runners are Windows **Server** images, and one Linux kernel per image;
see §14 for what that does and does not show. The minimum versions are
proposals for the owner (open question 1, §22).

**Later lists (P7), most popular first, then further back.**

| Step | Systems | Expected tier |
|---|---|---|
| a | Linux long-term kernels 5.4, 5.10, 5.15, 6.1, 6.6, 6.12 on both architectures; Linux `riscv64`; Android | 2 |
| b | FreeBSD (current and previous major), then NetBSD, then OpenBSD | 2 if a virtual machine can run in CI, else 3 |
| c | Windows on `aarch64`; Windows 8.1 and 7 | 3, perhaps 2 |
| d | macOS 10.15 back to 10.12, then to 10.10 | 3 |
| e | Linux 4.x, 3.x back to 3.6; 32-bit `x86` and `arm` | 2 under emulation, else 3 |
| f | Linux 2.6.39 back to 2.6.16; illumos and Solaris; DragonFly | 3 |
| g | Windows Vista, XP | 3, table-only; no current Rust target exists for them |
| h | **Our own OS** | 3 while it is a design; **1 as soon as its image boots in this repository's emulator**, because then CI can run it natively |

Each step is a small, separate change: a table, its provenance, and the
evidence the tier requires. Nothing in an earlier tier waits for a later one.

### 10.10 How old systems can be tested, honestly

| Means | Feasible here? |
|---|---|
| **System-call filters** that answer `ENOSYS` or `EPERM` for newer calls, on a current kernel, built with the repository's own BPF builder. | **Yes.** Exercises the fallback *paths*. It does not exercise an old kernel's *behaviour*. |
| **An emulated machine (QEMU)** booting an old kernel with a tiny initial file system that runs the statically linked test binary. | **Plausible, not established.** It needs QEMU on the runner and a source of old kernel and system images, which are outside artifacts with their own supply-chain question (V37; open question 4). For the BSDs and old Windows it also needs a whole installed system image. |
| **The repository's own emulators.** | **Not for other vendors' systems.** [EMU00](EMU00-emulator-framework.md) is the machine VOS images boot on, and nothing of it is implemented yet. **[repo]** [HOS00](HOS00-historical-os-simulator.md) builds "original, inspectable models" of historical systems for teaching, not the real kernels, so it says nothing about a real system's ABI. **[repo]** For **our own OS**, EMU00 is exactly the right test bed. |
| **A real machine or VM run by hand**, with the result recorded as an `observed` provenance. | **Yes**, and it counts for `Observed` on that entry, but not for Tier 1 or 2, which need repeatability. |
| **Table review only.** | **Always possible.** It yields Tier 3 and Unknown guarantees. |

Most of the "as far back as possible" list will therefore sit at Tier 3 for
a long time: present, compiled where a target exists, and claiming nothing.
That is the honest form of extensive support.

## 11. The fake

### 11.1 What it is

`host-fs-fake` is the **test instrument** (decision 8). The plain in-memory
backend for production is the separate crate `host-fs-memory` (§9.8); the two
share no code and no tree, because one is immutable and lock-free and the
other is mutable on purpose.

The fake is a mutable tree of nodes in memory. Each file node has bytes, a
link count, an id and a stamp; names in directories point at nodes, so two
names can point at one node (a hard link) and a name can hold a link target
(a symbolic link). The stamp is a counter that goes up by one on every name
change, so it is strict by construction. Nothing in it reads a clock, a
random source or the host. It uses `std` for its lock and is never linked
into a shipped program.

```rust
let fake = Fake::new(TreeSpec, Profile);        // build
let root: Dir = fake.root(Rights::READ);        // mint; as many roots as wanted
let ctl: FakeControl = fake.control();          // test side: mutate, plan, read the trace
```

`FakeControl` is held by the test, never by the consumer under test. It is
the "writer" and the "kernel" of the simulation.

### 11.2 Profiles: pretending to be any backend

A `Profile` fixes the guarantee report the fake gives **and makes its
behaviour agree with it**:

| Profile setting | Effect on behaviour |
|---|---|
| `link-count` Unknown | Counts exist in the tree but the report says Unknown, so the interface masks them. Tests that a consumer refuses at construction. |
| `stable-file-id` Absent | Ids are reported fresh on every look, as an unstable host would. |
| `name-change-stamp-strict` Absent | The stamp advances only when the test calls `ctl.tick()`, modelling a coarse clock. |
| `dir-read-serialises-rename` Absent or Unknown | `settle` returns without completing a pending rename (§11.3). |
| `no-hard-links`, `no-symlinks` Present | The mutations that would create them are rejected by the fake itself. |
| `name-exact` Absent | Lookups fold ASCII case, modelling a case-insensitive volume. |

Ready-made profiles mirror §9.9 column by column (`Profile::linux_ext4_6_18()`,
`Profile::fat()`, `Profile::opfs_snapshot()`, ...), so that a consumer can be
tested against "every backend" without owning one. They mirror the **design**
of §9.9; they are not evidence about the real hosts.

### 11.3 Fault and race injection

A **plan** is a list of rules. A rule is **data, not code** (D21a §6.1 has the
same requirement, for the same reason: plans can be stored, replayed, shown
in a failure report and generated for other languages). **[repo]**

```text
 rule    = when , then
 when    = the Nth backend call that matches { op?, directory?, name? }
           , "before" | "after"
 then    = one or more actions
 action  = mutate   (a change to the tree, as the writer)
         | answer   (replace one field of this call's result)
         | fail     (return this ErrorKind instead)
         | begin    (start a rename and leave it half done)
         | finish   (complete a half-done rename)
```

Every call a `Dir` or `File` makes on the fake is one **step**. Rules fire
between steps, so "the writer acted between look 2 and look 3" is stated
exactly and happens every time.

**Mutations** (a closed set): `write`, `grow`, `shrink`, `unlink`,
`link { from, to }`, `rename { from, to }` (atomic, replacing),
`replace_with_symlink`, `replace_with_file`, `replace_with_dir`,
`replace_with_special { fifo | socket | device }`, `swap_dirs`, `mount_at`
(mark a directory as another volume), `tick`.

**Half-done rename.** `begin rename { from, to }` puts the tree into the
state an onlooker can see on a real kernel: the file that `to` named has had
its **link count lowered**, but **`to` still means it**. `finish` switches
the name and stamps the file. What a `settle` does to a pending rename
depends on the profile:

```text
 profile says dir-read-serialises-rename is Present:
     settle(D)  ==>  every rename pending in D is finished first, then settle returns
 otherwise:
     settle(D)  ==>  returns at once; the rename stays half done
```

That one switch lets a test show both halves of the argument: with the
guarantee, the five looks refuse the attack; without it, they can be beaten,
which is why a consumer must not claim the `Assured` grade there.

**Answers no real race gives on demand.** `answer { field, value }` changes
one field of one look's result (`links = 2` on look 5, `id` differs on look
3, `stamp` moved on look 5). This is today's `Watched.change`. **[repo]**

### 11.4 The trace, and how order tests become ordinary tests

The fake records every step: which operation, on which node, with which
name, and a summary of the result. `ctl.trace()` returns it.

Today's deterministic tests of the loader, written against the private
`Looks` trait **[repo]**, become plain tests against the fake:

| Today (`safex-module-dir`, `unix.rs`) | With the fake |
|---|---|
| `a_load_takes_its_looks_in_order` | Load once; assert the trace's tail is `open_file, metadata(file), settle(dir), name_metadata(dir, name), settle(dir), metadata(file)` on the right nodes. |
| `a_load_judges_the_answer_of_each_look` | For each look, a plan with one `answer` rule; assert `HardLinked` or `Changed`, and how far the trace got. |
| `a_look_that_fails_ends_the_load` | For each look, a plan with one `fail` rule; assert the error and that the trace stops there, with no `read_at`. |
| `only_a_file_seen_three_times_with_one_name_is_taken` | A table test of the judgement (§7.2) in `host-fs` itself. |
| `swapping_in_a_hard_link_cannot_leak` (a soak) | A plan: `link` an outside file in as the name before `open_file`, `begin rename` over it after look 1. Deterministic, every run. The soak stays, on real backends only (§12.4). |
| `a_file_that_grows_after_its_size_was_asked...` | A plan: `grow` after the first `metadata(file)`; assert `TooLarge` and that exactly `max_bytes + 1` bytes were asked for. |

**Exhaustive interposition.** For a consumer operation and a set of
mutations, the fake can run the operation once cleanly to learn its `k`
steps, then run it again `k + 1` times, applying each mutation at each gap in
turn. Every single-interposition schedule is covered, with no seed and no
luck. This does not cover two writers acting at different gaps, or states
inside one host call other than the half-done rename; those limits are
stated in the report the helper prints.

## 12. The conformance suite

### 12.1 Shape

One crate, `host-fs-conformance`, holds every case. A backend's test supplies
a small **harness**:

```rust
pub trait Harness {
    /// Build this tree somewhere and return a root for it.
    fn build(&self, tree: &TreeSpec) -> Result<(Dir, Box<dyn Writer>), CannotBuild>;
    fn host(&self) -> HostDescription;      // os, version, architecture, file-system type
}
pub trait Writer { /* the mutations of §11.3 that this host can perform */ }
```

For a native backend the harness builds the tree in a fresh temporary
directory with the standard library and the backend's own crate (this is
test code with its own declared capabilities), and `Writer` performs real
links and renames. For the fake, both come from `FakeControl`.

**A case that cannot be built is "not run", never "passed".** A harness that
cannot create a symbolic link (Windows without the privilege), a FIFO, or a
second volume says so with `CannotBuild`, and the summary counts it. The
repository's lessons on capability skips hiding bugs, and on boundary tests
needing a POSIX host, are the reason. **[repo]** Qualification (§13) names
which categories may have "not run" cases.

Trees and expected results are **data** (`TreeSpec`, case identifiers,
expected `ErrorKind`), so that another language's port can run the same
cases (§17).

### 12.2 Categories

Each case has a stable identifier (`HFI-C3-07`). Cases run twice where it
makes sense: through `Dir`/`File`, and directly against the SPI.

| # | Category | What is checked (examples) |
|---|---|---|
| C1 | Names | Every rule N1 to N8, by table. A backend re-validates: an SPI call with a forged bad name is `InvalidName`. |
| C2 | The walk | Open a file three directories down; a missing name; a file where a directory is wanted and the reverse. |
| C3 | **Symbolic links** | A link as the leaf; as a middle directory; dangling; a loop; pointing inside the root; pointing outside. All `SymlinkRefused`, none followed. **Symlink swap**: a directory or file replaced by a link between two opens. `name_metadata` reports `Symlink` and reveals no target. |
| C4 | **`..` and escapes** | No `Name` for `..`, `.`, `/x`, `a/b`, `a\b`, `C:`, a NUL. A subdirectory handle cannot reach a sibling or the parent by any call. |
| C5 | Special files | FIFO with no writer: `open_file` returns promptly with `NotRegularFile`. Socket, device, directory-as-file. |
| C6 | **Bounded reads and oversize** | Exactly `max`, `max + 1`, empty, huge. A file over the limit is refused **before a byte is read**. A file that grows after its size was asked is read to `max + 1` and no further (asserted from the trace on the fake, from the file position evidence on real hosts). |
| C7 | Identity | Where Present: same file through two names has equal ids and `links == 2`; id survives a rename; stamp moves on link, unlink, rename. Where not Present: the field is `None`. |
| C8 | Listing | Sorted; limits enforced without truncation; `.` and `..` absent; names that fail N1 to N8 are reported and cannot be opened; a directory changed during the read does not crash or duplicate. |
| C9 | **Guarantee honesty** | For every guarantee a backend reports Present, a case that tries to **falsify** it on this host. `require` succeeds exactly on Present with sufficient evidence; Absent and Unknown both fail and are named in `Unmet`; a proof from another root is refused. |
| C10 | Attenuation | `restrict` only narrows; `only` opens the listed names and nothing else and does not list; a `Read`-only handle cannot list; rights never widen through `open_dir`. Two roots with different rights do not affect each other. |
| C11 | Error hygiene | No error or `Debug` output contains the temporary directory's path, an outside name or a descriptor number. |
| C12 | **One-name open** | Order of looks; each judgement row; a failing look stops the open. **Hard-link swap**, **rename-over**, **unlink and link again**, each at every gap (fake: deterministic; real hosts: §12.4). Short path where `no-hard-links` is Present. |
| C13 | Handle hygiene | A thousand opens and refusals leave the process's open-handle count where it was. A child process does not inherit a handle. |
| C14 | Volumes | A directory that is another volume is `CrossesVolume`. With `no-mount-crossing`: a bind mount of the same volume too. (Needs privileges on real hosts.) |

### 12.3 Negative controls

A suite that cannot fail proves nothing. The crate therefore contains
**saboteurs**: wrappers around the fake's SPI objects, and copies of the
provided algorithms, each broken in one way. The suite is run against each,
and **must fail, in the expected case**. A saboteur that passes is a failure
of the suite, and blocks.

| Saboteur | Must be caught by |
|---|---|
| follows a symbolic link on open | C3 |
| follows a link in `name_metadata` | C3 |
| accepts a name it should re-validate | C1 |
| opens a FIFO or device as a file | C5 |
| ignores `max_bytes` and returns the whole file | C6 |
| checks only the size, then reads without a cap | C6 (the growing file) |
| reports `links` as always 1 | C7, C12 |
| never moves the stamp | C7, C12 |
| reports a fresh id on every look while claiming `stable-file-id` | C7, C9 |
| claims a guarantee Present that its behaviour lacks | C9 |
| `settle` does nothing while the profile says it serialises | C12 |
| one-name open without the **second** settle | C12 (order) |
| one-name open that judges look 1 twice instead of look 5 | C12 (judgement) |
| one-name open that reads before the last look | C12 (trace) |
| `open_dir` returns a handle with wider rights | C10 |
| puts a host path in an error | C11 |
| leaks a handle on every refusal | C13 |
| crosses a volume | C14 |

The last three one-name saboteurs are the ones the loader's own notes say a
race test does not catch ("a loader without the second wait, or one that
judges its first look twice, passed every race run"). **[repo]** They are
whole alternative functions passed to the test as values; nothing is patched
at run time (rule 20).

The expected kill matrix (saboteur, first failing case) is checked in beside
the suite. A change that alters it is reviewed as a change to the security
evidence.

### 12.4 The race soak, on real backends

The fake shows the algorithm is right **given** the guarantees. Only a real
host can show whether the guarantees hold there. Each real backend keeps the
loader's two soaks, moved into `host-fs-conformance`:

- writer A renames a file over the name, again and again; writer B unlinks
  the name and links an outside file in again; the reader does one-name opens
  and **must never receive the outside file's bytes**;
- **zero tolerance**: one leak fails the run. A leak is never retried;
- a **smoke** size runs wherever the backend's tests run (a few thousand
  opens, time-capped);
- the **qualification** size is the one the loader's measurement used, 40
  runs of 30,000 opens per writer, in release mode, alone on the machine
  **[repo]**, and produces a qualification record (§13.2);
- the soak's result is evidence about **one host**. It is never used to turn
  a guarantee Present on a host that does not match the record exactly.

## 13. Review and qualification of backends

### 13.1 Unsafe code

| Rule | Detail |
|---|---|
| Where | Only `host-fs-linux`, `host-fs-posix`, `host-fs-windows`, `host-fs-wasi` (and later `host-fs-vos`). Every other crate in §15 carries `#![forbid(unsafe_code)]`. |
| What kinds | Three, each needing its own declared exception under [VER08a](VER08a-rust-capability-analyzer.md), which treats `unsafe`, inline assembly and foreign linkage as banned constructs **[repo]**: `unsafe` blocks (all four); **inline assembly** (`host-fs-linux` only: the one system-call stub per architecture); **foreign linkage** (`extern` blocks in the other three). |
| How much | Each `unsafe` block is one call, in one private module (`sys`), wrapped by a safe function whose signature takes and returns only owned handles, byte slices and integers. Nothing outside `sys` contains `unsafe`. |
| Stated | Each block has a `// SAFETY:` comment giving the contract of the call and why the arguments meet it. Each crate declares its exceptions in `required_capabilities.json` (`banned_construct_exceptions`). **[repo]** |
| Layouts cannot corrupt memory | Host-filled structures are byte buffers decoded by safe code (§10.6). The only exact `#[repr(C)]` types are the three passed to the host. |
| Parsing is safe code | Decoding directory records, UTF-16 names and kernel structures is done by safe functions over byte slices, with every length and offset checked. Those functions are fuzzed and run under Miri; Miri cannot run the system calls themselves, and the repository's lesson is to point Miri at the unsafe-adjacent code, not at the integration seam. **[repo]** |
| Review | A change to a `sys` module, an ABI table (§10.7), an allow-list, or how a report is computed is a security-sensitive review, and runs `/security-review` like any push (CLAUDE.md). The reviewer checks each `unsafe` block against its comment, and each changed table entry against its cited source. |
| Opt-in | As with the owner's choice for SIMD, a program gets unsafe code only by depending on a backend crate. A program that uses only `host-fs-memory` or the fake links none. |

### 13.2 What "qualified" means

Qualification is per **tuple**: (backend crate version, operating system and
version, architecture, file-system type). A tuple is qualified when all of
these hold, and the evidence is recorded in one small file per tuple under
`code/specs/data/host-fs-qualification/` (one file each, so that concurrent
changes do not collide):

1. the conformance suite passes, with **no case "not run"** in C1 to C6,
   C8 to C13, and any "not run" in C7 and C14 listed by name;
2. every negative control was caught in the same run;
3. every ABI table entry the backend uses on that tuple has status
   `Observed` (§10.6, §10.7);
4. the smoke soak passed; and, for every guarantee the tuple reports with
   evidence `Qualified`, a qualification-size soak passed and its numbers
   are in the record;
5. the unsafe review of §13.1 was done for that crate version;
6. every **[mem]** item of §21 that the backend relies on has been checked
   against its primary source, and the record cites it.

**`Qualified` evidence needs a live canary (decision 1).** A guarantee is
reported Present with evidence `Qualified` only on the exact tuple of a
record, **and only while a scheduled CI job re-runs that soak on that same
tuple** (§13.3). Two consequences, stated plainly:

- **A record can exist only for a tuple CI can run.** Hosted runners offer
  one kernel per image and it cannot be chosen. The existing measurement
  (Linux 6.18, ext4 **[repo]**) was made on a development machine; it
  becomes a record only if a CI lane runs that kernel series. Otherwise the
  record will be for whatever kernel the runner has.
- **When the runner's image moves to a new kernel series, the old record is
  no longer re-run.** The canary job compares the host it ran on with the
  record's tuple; on a mismatch it fails, files a drift issue, and the
  record is withdrawn until a soak on the new series passes. In between, the
  guarantee is Unknown and `HostileWriter` consumers are refused.

An unqualified tuple still works. Its report simply cannot contain a
`Qualified` answer, and its `Documented` answers are limited to what the
allow-list says for it. Nothing in this repository may describe a backend as
qualified, or a guarantee as verified, without such a record.

### 13.3 The breakage watch and the repair runbook

D12 accepts that talking to each OS directly means things will break, and
puts an agent on standby to mend them. This section is that agent's brief.
The process is specified here; **every instance of it is tracked as a GitHub
issue**, never in a shared file (CLAUDE.md rule 9).

**Canaries: what detects drift.**

| Canary | Runs | Detects |
|---|---|---|
| The conformance suite with its negative controls | On a schedule, on every Tier 1 and Tier 2 target; and on any change to a backend. | Behaviour that changed; a guarantee that stopped holding. |
| ABI self-checks (M2, M3, M4 of §10.6) | In the same job. | A constant, offset, size or symbol that no longer matches the host. |
| The host stamp | Every run records (OS, version, architecture, file system). The job compares it with the tables' `confirmed_through` and with every qualification record. | A runner image that moved to a version no table has confirmed; a record whose tuple is no longer being run. |
| Qualification soaks | Scheduled, for each tuple with a record. | An observed (`Qualified`) property that no longer holds. |
| New-release lanes | Added as soon as CI offers an image for a new OS release, including pre-release images. | Breakage before users meet it. |

**What a failure produces.** The job writes a small machine-readable report
and files **one GitHub issue** from it:

- label **`host-fs-drift`** (fixed), plus `security` if a guarantee is
  involved;
- title `host-fs drift: <os> <version> <architecture>: <what>`;
- body: the host stamp, the failing table entry or guarantee (by its stable
  identifier), expected and observed values, the failing case identifiers,
  and a link to the run;
- one issue per (host, entry). A repeat adds a comment instead of a new
  issue.

**The runbook.** For each `host-fs-drift` issue, in order:

| Step | Action |
|---|---|
| R1 | **Reproduce** from the run's report. If it does not reproduce and the run was infrastructure failure, say so on the issue and close it. |
| R2 | **Classify**: (a) a new OS version no table has confirmed; (b) a table entry that is wrong or changed; (c) a guarantee that no longer holds; (d) a defect in a backend or in the suite. |
| R3 | **If a guarantee is involved (c), fail closed first.** Change the allow-list so the guarantee is Unknown (or Absent, if shown false) for that host, and withdraw any qualification record. This change is urgent and may merge on its own. Only then investigate. |
| R4 | **For a table entry (a, b)**: find the primary source for that OS version (the vendor's header at that release, or its reference page). Add or correct the entry, with its `provenance`, and status `Unverified`. Cut a new table only if the value really differs from the previous range. |
| R5 | **Run M1 to M4 on the target.** On success, set the entries to `Observed` with the run as provenance and raise `confirmed_through`. If the target cannot be run, the entries stay `Unverified` or `Reviewed` and the tier stays 3. |
| R6 | **For a new version (a)**, additionally re-run the qualification soak if a record is wanted for it. A record is never carried over from an older version. |
| R7 | **Review.** Any change to a `sys` module, an ABI table, an allow-list or a qualification record runs `/security-review`. A change that makes any guarantee *more* Present than before also needs a human approval on the pull request. |
| R8 | **Record and close.** If the cause was a mistake, record a lesson with `lessons.py`. The pull request says `Closes #<n>`. |

**What the standby agent must not do.** Make a failing case pass by editing
the case, the expected result or the kill matrix; turn a guarantee Present
without the evidence its kind requires; add a default assertion; widen a
`sys` module beyond the call the fix needs; or mark an entry `Observed`
from a run on a different host.

**Adding a new OS version or a new OS to the matrix** is the same runbook
started on purpose: open an issue with the same label, then R4 to R8. A new
OS additionally needs the eleven items of §8.1. Our own OS follows the same
steps (D12).

## 14. CI matrix

Stated as what this repository's CI can actually do today. **[repo]** for
the runners (the workflows use `ubuntu-latest`/`ubuntu-24.04`,
`macos-latest`/`macos-14`/`macos-15`, `windows-latest`, and the
`wasm32-unknown-unknown` target); the rest is a plan, and none of it is
verified until P2 runs it.

| Target | Tier | Can CI run the suite? | How | Honest limit |
|---|---|---|---|---|
| Memory backend, fake | | **Yes, everywhere** | Plain tests. | They are models, not hosts. |
| Linux `x86_64`, ext4 | 1 | **Yes** | `ubuntu-24.04`. | One kernel, whichever the runner has. The kernel cannot be chosen. |
| Linux `aarch64` | 1 if a hosted ARM Linux runner is available, else 2 | **To be established** (V37) | An ARM runner; failing that, user-mode emulation of the test binary, which checks our numbers against the emulator's idea of them and not against a kernel. | Until one of these runs, the `aarch64` table is `Reviewed` at best. |
| Linux, with no C library on the path | 1 | **Yes** | The same binary; the backend makes no C-library call. A static build for a musl target additionally shows that nothing depends on glibc (V27). | Same kernel as above. |
| Linux, older kernel | 2 | **Simulated** | Run the suite under a seccomp filter that answers `ENOSYS`, and again `EPERM`, for `openat2` and `statx`, built with the repository's own BPF builder (`capability-runtime-conformance`). | Tests the fallback **paths**, not an old kernel's behaviour (§10.10). |
| Linux, overlayfs | 1 after P2 | **Required by decision 4** | An overlay mount made in the job (hosted runners allow root), or a container job. | Not yet shown to work in this repository's CI. Until it passes, overlayfs is Unknown. |
| Linux, tmpfs / xfs / btrfs / FAT | 2 | **Possible, not yet shown** | tmpfs is present on the runner; the others need a loop mount with root. | Until a job exists and passes, their rows in §9.2.5 stay Unknown. |
| macOS `aarch64`, APFS | 1 | **Yes, on a schedule, not per pull request** | `macos-14` / `macos-15`. | The repository's lesson: gating every pull request on hosted macOS runners starves the queue. **[repo]** |
| macOS `x86_64` | 1 while a hosted Intel image exists | **Yes, on a schedule** | `macos-15-intel` is used elsewhere in this repository. **[repo]** | Intel images are being retired by the host; when they go, this drops to Tier 3. |
| Windows `x86_64`, NTFS | 1 | **Yes** | `windows-latest`. | The image is Windows **Server**, not Windows 10 or 11 client. The file APIs are shared, but a client-only difference would not be seen. Symbolic-link cases may be "not run" without the privilege; junction cases need none. |
| FreeBSD, NetBSD | 3 | **Compile-only** | `cargo check --target` if the standard library for the target can be installed (V28). | Never run. Tables `Unverified`. Not qualified. |
| OpenBSD | 3 | **Not checked** | No prebuilt standard library for the target. **[mem V28]** | Tables only. |
| WASI preview 1 | 3 at first | **Compile-only** | Build for the WASI target. | Running needs a runtime that implements `path_open`; whether the repository's own `wasm-runtime` does is not established (V29). |
| Browser | 3, plus logic tests | **Compile-only** for the target; the decoder and its budgets are tested natively | Feed the Rust decoder hand-made buffers; test the JavaScript walker against a stand-in for the handle API. | A real browser run needs a headless browser in CI, which B06 records as an open problem. **[repo]** |
| Our own OS | 3 | **No** | Nothing exists to run. | Becomes Tier 1 when an image boots in the repository's emulator (§10.9). |

The qualification-size soak is **not** a pull-request job. It runs on demand
and when a kernel, runner image or backend `sys` module changes.

## 15. Packaging

### 15.1 Crates

All under `code/packages/rust/`. Each has `BUILD` (and `BUILD_windows` where
needed), `README.md`, a sharded `CHANGELOG.d/`, and
`required_capabilities.json`, as the repository requires.

| Crate | Contents | `std`? | Unsafe | Declares |
|---|---|---|---|---|
| `host-fs` | The interface (§4 to §8). | `no_std` + `alloc` | forbidden | no capabilities: it makes no host call |
| `host-fs-memory` | The immutable in-memory backend (§9.8). Production code. | `no_std` + `alloc` | forbidden | none |
| `host-fs-fake` | The mutable test backend: profiles, plans, trace (§11). Test-only. | `std` | forbidden | none |
| `host-fs-conformance` | Cases, saboteurs, soak, harness trait, ABI self-check helpers (§12, §10.6). A library, used as a dev-dependency. | `std` | forbidden | none itself; each backend's test harness declares what it does |
| `host-fs-linux` | Linux and Android, by raw system calls (§10.2). `cfg(any(target_os = "linux", target_os = "android"))`. | `std` | yes, in `sys`: `unsafe` and inline assembly | `fs:read`, `fs:list` beneath the directory the application passes to `open_root`; the `unsafe_code` and inline-assembly exceptions |
| `host-fs-posix` | macOS, FreeBSD, NetBSD, OpenBSD, through each system's own C library (§10.3). | `std` | yes, in `sys`: `unsafe` and foreign linkage | the same `fs` capabilities; `ffi:call` on the system C library; the exceptions |
| `host-fs-windows` | `cfg(windows)` (§10.4). | `std` | yes, in `sys`: `unsafe` and foreign linkage | the same, for `kernel32` and `ntdll` |
| `host-fs-wasi` | `cfg(target_os = "wasi")`. | `std` | yes, in `sys` | the same, for the WASI imports |
| `host-fs-browser` | A JavaScript walker and a safe Rust decoder into `host-fs-memory` (§9.7). | `no_std` + `alloc` possible | forbidden | none in Rust; the JavaScript module reads the granted directory |
| `host-fs-native` | A few lines: re-exports `open_root` from whichever native backend matches the target. For applications only. | `std` | forbidden | whatever the selected backend declares |
| `host-fs-vos` (future) | Our own OS (§9.10). | `no_std` + `alloc` | yes, in `sys` | as its contract says |

**Third-party dependencies: none, in any crate of this family** (D10, D12).
The only things linked beyond the Rust toolchain are libraries that are part
of the operating system. In B06's terms this family adds nothing to any
allow-list, and gives the existing `libc` users in the repository
(`bounded-source-file`, `capability-runtime-conformance` **[repo]**) a
first-party place to move to when they are next worked on.

Host-specific code is `cfg`-gated at the crate root, as the repository's
lesson on Linux-only native crates requires. **[repo]**

### 15.2 Dependency direction

```text
        applications (code/programs/rust/*)
          │              │                  │
          ▼              ▼                  ▼
   host-fs-native     consumers        host-fs-memory   (embedded trees)
    │    │     │      (libraries)           ▲
    ▼    ▼     ▼          │                 │
 linux posix windows      │          host-fs-browser
    │    │     │   wasi   │                 │
    └────┴─────┴────┴─────┴─────────────────┘
                          ▼
                       host-fs            (depends on nothing)

  host-fs-fake        ──▶ host-fs                         (tests only)
  host-fs-conformance ──▶ host-fs, host-fs-fake, host-fs-memory
                          (dev-dependency of every backend)
```

Rules:

- **R-1.** A library crate may depend on `host-fs` and `host-fs-memory`, and
  on `host-fs-fake` and `host-fs-conformance` as dev-dependencies only. It
  MUST NOT depend, at any level, on `host-fs-linux`, `-posix`, `-windows`,
  `-wasi`, `-browser`, `-native` or `-vos`.
- **R-2.** Only backend crates and `host-fs-conformance` may name
  `host_fs::spi`.
- **R-3.** No crate in this family has a global backend, a default root, or a
  function that returns a handle without being given one or a host path.
- **R-4.** `host-fs` has no dependencies at all. No crate in the family has
  a third-party dependency.
- **R-5.** `host-fs-fake` is never a normal (non-dev) dependency of anything
  shipped.

**Where they are enforced (decision 12): in the existing capability
analyzer**, `ca-capability-analyzer`
([VER08a](VER08a-rust-capability-analyzer.md)). It already reads every
`Cargo.toml` with its own TOML reader and already has a deny-by-default name
allow-list. **[repo]** It does **not** yet have a rule about which first-party
crates a package may depend on; today it only lists third-party names as
unanalyzed. **[repo]** R-1, R-2, R-4 and R-5 are therefore **new rules to be
added to VER08a** (spec first), and are a recorded gap until they land. They
are not claimed as enforced by this document.

### 15.3 How an application assembles it

```rust
// code/programs/rust/some-tool/src/main.rs  -- the application boundary
fn main() -> ExitCode {
    // 1. The only host path in the program.
    let root = match host_fs_native::open_root(Path::new("rules"), &host_fs_native::Options::read_only()) {
        Ok(root) => root,
        Err(e) => return fail(e),
    };
    // 2. Narrow before delegating (rule 18): the loader lists nothing.
    let root = root.restrict(Rights::READ);
    // 3. The consumer checks what it needs, once, and may refuse.
    let loader = match DirectoryLoader::new(root, WriterModel::NoConcurrentWriter, HardLinks::Refused) {
        Ok(loader) => loader,
        Err(unmet) => return fail(unmet),      // prints which guarantees are missing or unknown
    };
    // 4. Inject. The library below never sees a path or a backend.
    run(&loader)
}
```

A test replaces step 1 with `Fake::new(tree, profile).root(Rights::READ)`,
and a program with embedded modules replaces it with a frozen
`host-fs-memory` tree.
Nothing else changes, and no process-wide state is set or restored.

## 16. The SafeX loader on this interface

### 16.1 Requirements mapped

Each requirement of SAFEX23 §7.3's reference directory loader **[repo]**, and
what provides it.

| SAFEX23 §7.3 requires | Provided by |
|---|---|
| Resolve every ID relative to a root handle opened once; never canonicalise, check a prefix and open. | `Dir`; one `open_dir` per ID segment, `open_file` for `<last>.safex`. There is no path to canonicalise. |
| Refuse **every** symlink, junction and reparse point. | `no-follow-open`. |
| Open without blocking; check through the handle that it is a regular file. | `non-blocking-open`, `handle-metadata`; `open_file` refuses anything else. |
| Refuse a file with more than one name; ask the name after the handle; same device and inode; `nlink == 1`. | `open_file_one_name` (§7), needing `link-count` and `stable-file-id`, or `no-hard-links`. |
| Wait for a change of the directory in progress; ask the handle again; refuse a moved change time. | Looks 2, 4 and 5; `dir-read-serialises-rename`, `name-change-stamp-strict`. |
| Read at most `max_bytes + 1`; `TooLarge`. | `File::read_bounded`. |
| Map an ID to `<root>/<id>.safex` and nothing else. | Loader code: a `ModuleId` segment is lowercase ASCII, so each is a valid `Name`; the loader appends `.safex` to the last. |
| "A file system mounted under the root is followed into" (listed as **not** covered). | Now refused: `same-file-system` always, `no-mount-crossing` where Present. A strengthening; SAFEX23 would be updated to say so. |
| "On a case-insensitive file system, `a` also opens `A.safex`" (not covered). | Still not covered unless `name-exact` is Present. IDs are lowercase, so two IDs still never mean one file. |

### 16.2 What the loader requires, and when it refuses

The loader no longer takes a path. It takes a `Dir` and two explicit choices,
neither of which has a default, following D21a's rule that an adapter's mode
is stated and not assumed. **[repo]**

```rust
pub enum HardLinks   { Refused, Allowed }               // today's allowing_hard_links
pub enum WriterModel { NoConcurrentWriter, HostileWriter }   // no default (decision 5)
DirectoryLoader::new(root: Dir, writers: WriterModel, links: HardLinks) -> Result<Self, Unmet>
```

| Choice | The loader requires | Then |
|---|---|---|
| always | `no-follow-open`, `handle-metadata`, `non-blocking-open`, `same-file-system` | Otherwise `Unmet`. |
| `HardLinks::Allowed` | nothing more | Plain `open_file`. The application has accepted that a module may be a link to a file elsewhere. |
| `HardLinks::Refused`, `NoConcurrentWriter` | `OneName` at grade `Friction` (or better) | Five looks. The application has stated SAFEX23's deployment assumption: no untrusted party can write beneath the root. |
| `HardLinks::Refused`, `HostileWriter` | `OneName` at grade `Assured` | Five looks, and the claim of §7.3. Refused on every host where that grade cannot be proved. |

What that means per backend, by §9.9 as designed:

| Backend | `Allowed` | `Refused` + `NoConcurrentWriter` | `Refused` + `HostileWriter` |
|---|---|---|---|
| Linux, allow-listed fs | loads | loads | loads **only** on a tuple with a qualification record and strict stamps (so: kernel 6.13 or later, and soaked); otherwise refused |
| Linux, overlayfs, FAT, network, FUSE | loads | **refused** (`link-count` unknown) | refused |
| macOS APFS; Windows NTFS | loads | loads | refused, until a soak qualifies it |
| WASI | loads | **refused**: link counts are Unknown there, and the loader never accepts an assertion (decision 3) | refused |
| Browser snapshot; `host-fs-memory`; our own OS as sketched in §9.10 | loads | loads | **loads, and the claim is strictly stronger than on any native host**: there are no hard links to refuse, no symbolic links, and (snapshot) no writer |

**A behaviour change, stated plainly.** Today the loader runs its five looks
on any Unix file system and documents the weak spots. Rebuilt on this
interface it **refuses to construct** with `HardLinks::Refused` on a volume
whose link counts are unknown (overlayfs, FAT, network, FUSE). That follows
directly from D4. It will stop some setups that work today, notably module
directories on a container's own overlay root. The application's ways out
are a real volume or `HardLinks::Allowed`. An assertion does not help: the
loader never accepts `Asserted` evidence (decision 3). For overlayfs this is
temporary: it is to be qualified in P2 (decision 4), after which its row is
whatever was found.

### 16.3 What stays the loader's own business

The manifest (`fs:read`, `fs:list`, with today's targets **[repo]**), the
`.safex` extension, mapping `FsError` to `LoadError` (`NotFound`,
`TooLarge`, `HardLinked`, `Refused` with a fixed, path-free reason), and the
documentation of what is not covered: whoever can write in the directory
chooses what is loaded (use a lock); an outside file whose last outside name
is later removed becomes loadable through a link made earlier; no timeout.
None of those is changed by this interface.

## 17. Language-neutral and Rust-specific

D1 asks that the contract can later be generated for other languages from
`required_capabilities.json`. The split:

| Language-neutral (the contract) | Rust-specific (this realisation) |
|---|---|
| The operation table of §5.1: names, inputs, results, error kinds. | Traits, `Box<dyn ...>`, `&self`, `Result`. |
| The `Name` rules N1 to N8, as a table of accept and reject cases. | The `Name` newtype. |
| The mapping of manifest actions to operation groups (§4.3): `fs:read` to the read group, `fs:list` to the list group. A manifest that declares only `fs:read` yields an interface with **no** `list` method. | `Rights` as a runtime set on one type. A generator may instead emit separate types per group, which is stronger. |
| The guarantee identifiers, the three states, the four kinds of evidence, the `require` rule and the shape of `Unmet`. | `Assured`, the bundle newtypes. |
| The judgement table and look order of §7. | The function in `host-fs`. |
| The fault-plan grammar of §11.3 and the trace format. | `FakeControl`. |
| Conformance cases as data: `TreeSpec`, case identifier, expected result, and the kill matrix. | The test harness trait. |
| The rule that fields are masked unless their guarantee is Present. | `Option` fields. |
| "Handles cannot be forged, cloned, serialised, or used to reach the parent." | Private fields, crate boundaries, `#![forbid(unsafe_code)]`. Other languages need their own mechanism; VER00 §8.6.4 and D21a §4.3 say what TypeScript, Python and Ruby can and cannot give. **[repo]** |
| Synchronous semantics of each operation. | Other lanes may present the same operations asynchronously (D21a's are promises); the meanings and the guarantees do not change. |

**Generation gap, recorded (rule 17).** Today the Rust generator emits
witness tokens only (VER23a §2.2 **[repo]**), and the shared operation
catalog the TypeScript lane plans is not built (D21b §1 **[repo]**). So in
P1 to P3 a consumer's interface is **hand-written** against `host-fs`: a
narrow injected bridge, as rule 17 allows during migration. Nothing here
claims generation exists. When a catalog exists, this contract is intended
to enter it as one reviewed profile (working name `dir-handle-read-v1`); and
under VER38 the same operation table could be written as a Warrant host
contract, with `host-fs` as its Rust mirror. Both are future work for those
specs' owners to accept, not decisions made here. The same holds for §9.10.4:
VOS02's conformance check compares Warrant text, so until this contract has
a Warrant form, "one contract, not two" is kept by citation and by the shared
conformance data, not by a machine check.

## 18. Writing: a sketch for phase 6

Not specified. Recorded so that phase 1 does not close a door.

| Topic | Direction |
|---|---|
| Rights | `Create`, `Write`, `Delete`, mapping to `fs:create`, `fs:write`, `fs:delete`. A read-only handle can never gain them. |
| Operations | `create_dir(name)`; `create_file_new(name)` (exclusive: never opens anything that exists); `File::write_at`, `File::sync`; `remove_file(name)`, `remove_dir(name)`; `rename(from_name, to_dir, to_name, Replace \| NoReplace)`; `Dir::sync`. |
| No "open for writing by name" | The repository's lesson: `O_NOFOLLOW` does not stop a write through a planted hard link. **[repo]** An existing name is never opened for writing. Content is replaced by writing a fresh sibling and renaming it over the target. |
| Provided algorithm | `atomic_replace(name, bytes)`: exclusive temporary sibling, write, sync, rename over, sync the directory. One copy, in `host-fs`, like the one-name open. |
| No-clobber | The lesson that a rename into a backup path can overwrite an occupant **[repo]** means `NoReplace` must be a real primitive (`renameat2(RENAME_NOREPLACE)` on Linux, a no-replace rename on Windows, where a plain rename does not replace at all **[repo]**), with a guarantee saying whether the host has one. |
| New guarantees | `exclusive-create`, `atomic-replace`, `no-replace-rename`, `durable-sync`, `dir-sync`, `quota-reported`. |
| Probing | With a writable scratch directory on the same volume, a backend could **test** at mint what phase 1 can only look up (does a rename stamp the file? is the stamp strict?). That would be a fifth kind of evidence. |
| Fake | Crash injection (unsynced data dropped), short writes, no space, a torn rename, as D21a §6.1 already lists for its lane. **[repo]** |
| Browser | Sync access handles for writes; quota errors; live mode becomes necessary. |

## 19. Threat model

### 19.1 What this design defends against

| Threat | Defence |
|---|---|
| **Name injection**: a consumer is given `../x`, `/etc/passwd`, `a/b`, `C:\x`, `CON`, a name with a NUL. | No `Name` can be built for any of them (§4.2), and backends re-validate. |
| **Symbolic links, junctions, reparse points** anywhere beneath the root, placed before or during an operation. | One component per open, never followed (`no-follow-open`). There is no check-then-open: the open is the check. |
| **Swapping a directory or file for something else between two operations.** | Handles mean objects, not names. What was opened is what is read; type and size are asked of the handle. |
| **A file planted as a hard link** to a file outside the root. | One-name open (§7): refused at rest wherever link counts are known. |
| **A writer racing the open** with links and renames. | One-name open at grade `Assured`, on hosts where its guarantees are Present; elsewhere the looks are friction and the consumer is told so before it starts. |
| **Oversized or growing files, FIFOs, devices.** | Bounded read; non-blocking open; regular files only. |
| **A mount beneath the root.** | `same-file-system` always; `no-mount-crossing` where Present. |
| **An over-broad grant passed down by mistake.** | Attenuation by `restrict`, `only`, subdirectory handles and single `File`s (§4.3). |
| **A backend that cannot keep a promise**, discovered half way through. | Construction-time `require`; Unknown is refused. |
| **Host paths leaking into diagnostics.** | No error or debug output carries one (§5.5). |

### 19.2 What it does not defend against

- **Whoever may write beneath the root chooses what is read.** The interface
  makes sure a consumer reads only what is beneath the root; it cannot make
  the content trustworthy. Pin content with hashes (SafeX: a lock).
- **A privileged or kernel-level attacker**, a malicious file-system driver,
  a FUSE server, a network file server, or a WASI runtime that lies. The
  guarantee report trusts the host's own answers about itself, including its
  kernel release string.
- **Other handles in the same process.** Code that already holds a
  descriptor, or that can call the host directly, is not constrained by this
  interface.
- **Code that goes around the interface**: `std::fs`, `unsafe`, a foreign
  library. See §19.3.
- **Side channels**: timing, the order of errors, how long a settle waited,
  which names exist (a consumer with `Read` can learn whether a name exists).
- **History.** One-name open describes the moment of the open. A link made
  earlier, whose other names have since gone, is an ordinary file with one
  name (SAFEX23 says the same **[repo]**).
- **Hangs.** No operation has a timeout.
- **Denial of service** by a writer who keeps changing a file: opens fail
  with `Changed`. They fail closed; they do not succeed wrongly.
- **Case folding, Unicode normalisation and short-name aliases**, unless
  `name-exact` is Present.
- **Side effects of opening a device** that a writer swaps in for a file. The
  open is non-blocking and the handle is closed at once, but on some hosts
  merely opening certain devices has an effect.

### 19.3 Defense in depth, stated plainly

Per rule 19: **nothing in this document is a sandbox, and no single layer of
it is claimed to hold on its own.** The handle types stop honest code from
going wider than its grant. They do nothing against code that names the host
API directly. The layers this design contributes, and the independent ones
it relies on, are:

| Layer | Checks | Known way around |
|---|---|---|
| Handle types, sealed construction, single-component names | What a consumer can ask for through the interface. | Not using the interface. |
| Backends: no-follow opens, volume check, bounded reads | What the host is asked to do. | A host that does not do what it says; an unverified **[mem]** assumption. |
| Guarantee report and `require` | That a consumer's needs match the host, before it starts. | A wrong allow-list entry; a lying host; an assertion that is false. |
| Conformance suite with negative controls; the fake's exhaustive interposition | That backends and the provided algorithms behave as specified. | Cases nobody wrote; states inside one host call. |
| Race soak | That a `Qualified` guarantee still holds on one host. | A different kernel or file system; rare schedules. |
| Dependency rule R-1, the capability analyzer (VER08a), the runtime gate (VER08b) | That a library does not link a backend or call the host. | Each is described, with its own gaps, in its own spec. |

The aim is that an escape needs several independent failures, and that each
layer leaves evidence a reviewer can read. Missing checks (the dependency
rule, most of the CI matrix) are recorded as missing, not as passed.

## 20. Phases

Each phase is its own branch and pull request, spec first, with tests,
changelog shard and README, per the repository's workflow.

| Phase | Delivers | Accepted when |
|---|---|---|
| **P1** Interface, memory, fake, conformance | `host-fs`, `host-fs-memory`, `host-fs-fake`, `host-fs-conformance`. | `host-fs` and `host-fs-memory` build as `no_std` with `alloc` (checked by building for a target that has no `std`). Every category C1 to C14 runs against the fake's default profile and passes; the categories that apply run against `host-fs-memory`. Every saboteur of §12.3 is caught by its expected case, and the kill matrix is checked in. Every ready-made profile yields the report of its §9.9 column. The six order tests of §11.4 exist as tests against the fake. Exhaustive interposition of one-name open with `link`, `rename`, `unlink`, `begin rename` shows no accepted outside file under the strict profile, and shows at least one under a profile without `dir-read-serialises-rename` (so the test can fail). All four crates forbid unsafe code, have no dependency outside this family, and exceed 95% line coverage. |
| **P2** Tier 1, natively, with no crate | Three slices, each its own pull request: **P2a** `host-fs-linux` (`x86_64`, `aarch64`) and `host-fs-native`; **P2b** `host-fs-posix` for macOS (`aarch64`, `x86_64`); **P2c** `host-fs-windows` (`x86_64`). Also the drift-watch workflow of §13.3 and the VER08a rules of §15.2. | No `Cargo.toml` in the family names a third-party crate. Each ABI table entry used has provenance, and status `Observed` on every target CI ran (M1 to M4), `Unverified` elsewhere. The suite and smoke soak pass on each Tier 1 target; on Linux also under the simulated-`ENOSYS` and simulated-`EPERM` filters. Version detection, `HostTooOld` and the newer-host policy are tested by injecting version answers. **overlayfs is qualified** (decision 4): V15 verified, suite and soak run on an overlay mount, §9.2.5 updated from the result. Each **[mem]** item a backend uses is verified and cited. The unsafe review of §13.1 is recorded per crate. The scheduled canary job exists and has filed, and closed, at least one deliberately provoked `host-fs-drift` issue. Every file system and version not actually run stays Unknown. |
| **P3** SafeX loader rebuilt | `safex-module-dir` on `host-fs`; `rustix` removed. | The loader's crate forbids unsafe code and depends on `host-fs` only (plus the fake for tests). Its existing attack tests pass, re-expressed through the conformance harness on the Tier 1 targets, and deterministically on the fake. A qualification-size soak passes on a Linux tuple that CI re-runs, with this backend, and its record is checked in. `rustix` no longer appears in any `Cargo.toml` or lockfile of the SafeX crates. SAFEX23 §7.3 is updated: the constructor, the two explicit choices, the refusal on unknown link counts, the mount change, and that assertions are never accepted. |
| **P4** WASI | `host-fs-wasi`, with our own preview 1 imports. | Builds; runs under a runtime if one is available, otherwise recorded as compile-only and every host-dependent guarantee Unknown. |
| **P5** Browser | `host-fs-browser`, snapshot mode. | The decoder rejects every malformed or over-budget buffer (fuzzed); the JavaScript walker is tested against a stand-in; the SafeX loader runs on the resulting `Dir` with `HostileWriter`. A real-browser run is recorded as done, with its browser and version, or as not done. Live mode is a separate, later slice. |
| **P6** Writes | A spec first (HFI01), then the operations of §18. | Set by that spec. |
| **P7** Back-fill: older versions and more systems | The steps of §10.9's later list, one small change each, in that order, continuing indefinitely. Also the Windows `name-exact` check. | Per step: a table with provenance for every entry; the evidence its tier requires; no guarantee Present that rests on an `Unverified` entry; the matrix in §10.9 updated in the same change. |
| **P8** Our own OS | `host-fs-vos`, when the VOS program has a file-system server contract. | The contract has K-1 to K-10 or the report says which are missing; the suite runs on an image in the repository's emulator. Until then `host-fs-memory` serves VOS images. |

Compared with the first draft, Windows moved from P4 into P2 (it is Tier 1),
the BSDs moved from P2 into P7 (they cannot be run in CI yet), and P7 and P8
are new (D11, D12).

## 21. To verify before relying on it

Everything marked **[mem]** above. None of it was checked against a primary
source while writing this document.

| # | Item |
|---|---|
| V1 | Component length limits: 255 bytes on common Unix file systems; 255 UTF-16 units on NTFS; whether any supported host has a smaller limit. |
| V2 | The full list of Windows reserved device names, including `COM0`/`LPT0` and the superscript-digit forms; which Windows versions treat `NUL.txt` as the device. |
| V3 | FreeBSD Capsicum: that `cap_rights_limit` can be applied to a descriptor without entering capability mode, and the right names needed for lookup, read, stat and directory read. |
| V4 | That no supported host needs more than 64 bits of volume identity and 128 bits of object identity (Windows `FILE_ID_INFO`). |
| V5 | The error each system returns for `O_NOFOLLOW` on a symbolic link: Linux and macOS `ELOOP` (and `ENOTDIR` with `O_DIRECTORY`?), FreeBSD `EMLINK`, NetBSD `EFTYPE`, OpenBSD `ELOOP`. |
| V6 | That btrfs subvolumes, and possibly overlayfs, report differing device numbers within one mount, so that the volume check refuses to cross them. |
| V7 | The kernel versions in §9.2.1 (`openat` 2.6.16, `O_CLOEXEC` 2.6.23, `O_PATH` 2.6.39, `fstat` on an `O_PATH` descriptor 3.6). |
| V8 | That `O_PATH\|O_NOFOLLOW` on a symbolic link yields a descriptor whose `fstat` is the link's own metadata, on every architecture, and that the Rust standard library's `File::metadata` works on such a descriptor. |
| V9 | `openat2`: first kernel (5.6), the layout of `open_how`, the values and exact meaning of each `RESOLVE_*` flag, **in particular that `RESOLVE_NO_XDEV` refuses bind mounts of the same file system**, and when it returns `EAGAIN`. (Its number is in V31.) |
| V10 | `statx`: first kernel (4.11), the mount-id field (5.8), and that its result mask does **not** reliably say whether a file system's inode number or link count is real. |
| V11 | Multigrain timestamps: that they landed in 6.13, which file systems opt in, whether a reader of `ctime` always sees distinct values for two successive name changes, and whether user space can detect the feature other than by kernel release and file-system type. |
| V12 | Whether Android's application seccomp policy kills the process on `openat2` or `statx`. |
| V13 | (Withdrawn. It asked which C libraries wrap `statx` and `openat2`; the Linux backend no longer calls a C library.) |
| V14 | `fstatfs` magic numbers for ext4, xfs, btrfs, tmpfs, f2fs, overlayfs, FAT, exFAT, NFS, CIFS/SMB2, 9p, FUSE, ZFS. |
| V15 | overlayfs: when inode numbers and link counts are stable (the `xino` and `index` options) and what a reader sees across copy-up. |
| V16 | FAT and exFAT on Linux: how inode numbers are made and that the link count is constant; whether `no-hard-links` can be stated as Documented. |
| V17 | macOS: availability of `openat`, `fstatat`, `O_CLOEXEC`, `O_NOFOLLOW_ANY`; behaviour of `O_NONBLOCK` on FIFOs; `f_fstypename` values. |
| V18 | APFS and HFS+ (Apple): stable inode numbers and correct link counts, including for hard links on HFS+ (Apple). |
| V19 | POSIX on whether `rename` updates the renamed file's change time; what each of APFS, UFS, ZFS and NTFS actually does for link, unlink and rename. |
| V20 | That OpenBSD refuses system calls not made from its C library, and that macOS does not support direct system calls as a stable interface. |
| V21 | The exact symbol to declare for each function of §10.3 on each system and architecture: `$INODE64` variants on Intel macOS and their absence on ARM macOS; NetBSD's versioned names (`__stat50` and later); `fstatvfs` versus `fstatfs`. **Now ours to get right: no crate resolves them.** |
| V22 | Windows, all of §9.5: `NtCreateFile` relative opens through `RootDirectory`; `FILE_OPEN_REPARSE_POINT`; that volume mount points are reparse points; `FILE_ID_INFO` and its availability; that FAT file ids can change; `NumberOfLinks`; `FILE_SUPPORTS_HARD_LINKS`; `ChangeTime` semantics; default case-insensitive lookup; how to obtain a handle's exact long name. |
| V23 | WASI preview 1: signatures and flag values of `path_open`, `path_filestat_get`, `fd_filestat_get`, `fd_readdir`, `fd_pread`; that a clear `SYMLINK_FOLLOW` refuses a final-component link; what common runtimes report for device, inode and link count. |
| V24 | WASI preview 2 `wasi:filesystem`: `open-at`, `is-same-object`, the metadata hash, and the absence of device and inode numbers. |
| V25 | Browser, all of §9.7: which OPFS calls are synchronous and where; that sync access handles are worker-only and OPFS-only; their locking modes; that OPFS has no symbolic or hard links; case sensitivity of OPFS names; `isSameEntry`; the cross-origin isolation requirement for `SharedArrayBuffer`; how the File System Access API treats symbolic links in a picked directory. |
| V26 | (Withdrawn. It asked about `wasm-bindgen` under `#![forbid(unsafe_code)]`; the browser backend no longer uses it.) |
| V27 | That a test binary whose file-system backend makes only raw system calls builds statically for `x86_64-unknown-linux-musl` on the hosted Ubuntu runner with only a `rustup target add`, and runs there. |
| V28 | Which BSD targets have a prebuilt Rust standard library, so that `cargo check --target` works in CI. |
| V29 | Whether the repository's `wasm-runtime` implements enough of WASI preview 1 (`path_open`, `fd_readdir`) to run the suite. |
| V30 | The current Linux directory-locking behaviour that makes a directory read wait for a rename, and the state of upstream work to relax it. Today's only evidence is the SafeX measurement on 6.18 with ext4. **[repo]** |
| V31 | **Linux raw system calls.** The calling convention on `x86_64` and `aarch64` (registers, clobbers, the error range); every number and flag value in §10.2's table, including the two flags that differ between the architectures; that `riscv64` shares `aarch64`'s table; the layouts of `linux_dirent64`, `statx`, `new_utsname` and the first word of `statfs` on each architecture; the kernel's stated ABI-stability policy. |
| V32 | **macOS and BSD declarations.** That `openat` must be declared variadic, and how variadic calls differ on Apple's ARM ABI; every constant (`O_*`, `AT_*`, error numbers) per system; the layouts of `struct stat`, `dirent` and `statfs` per system and architecture. |
| V33 | **Windows boundary.** Which of §10.4's functions are exported by `kernel32` and since which Windows version; that no documented `kernel32` function opens a child by name relative to a handle; that `RtlGetVersion` is unaffected by compatibility shims; whether the `raw-dylib` link kind is available and suitable; that the Rust standard library itself links `ntdll` and uses `NtCreateFile`. |
| V34 | **Version detection.** The `sysctl` names and value formats on macOS and FreeBSD; the Darwin-to-macOS version mapping; what NetBSD and OpenBSD report; the build numbers that separate Windows 10 releases and Windows 11. |
| V35 | **The Rust toolchain's own minimum OS versions** per target (Linux kernel and glibc, macOS on each architecture, Windows), and which lower-tier targets exist for older Windows. |
| V36 | That `/proc/self/fdinfo/<n>` shows a descriptor's open flags in octal, including the close-on-exec flag, on the kernels in use. |
| V37 | **CI reality.** Whether a hosted ARM Linux runner is available to this repository; which kernel series the hosted Ubuntu images run and how often it changes; whether QEMU (and hardware virtualisation) is usable on hosted runners; where trustworthy old kernel and system images would come from; the retirement dates of hosted Intel macOS images. |
| V38 | **Dates of old primitives** in §10.8: `openat` (Linux 2.6.16, macOS 10.10), `O_CLOEXEC` (2.6.23), `FileIdInfo` (Windows 8), `GetFileInformationByHandleEx` and `GetVolumeInformationByHandleW` (Vista); `openat` and `O_NOFOLLOW` on illumos and Solaris. |

## 22. Open questions for the owner

The twelve questions of the first draft are settled (§1.3). These are new,
raised by D10 to D12.

1. **Minimum supported versions for Tier 1.** Proposed: **Linux 4.19**
   claimed, with a hard floor of 3.6; **macOS 11**; **Windows 10 version
   1809**. Older versions arrive through P7 at Tier 2 or 3. Accept, or name
   others?
2. **A host newer than every table.** §10.7 keeps `Documented` guarantees and
   drops `Qualified` ones. Should `Documented` guarantees also become Unknown
   until CI has confirmed the new version? That is safer, and it means a
   consumer that needs link counts stops working on every new OS release
   until the standby agent catches up.
3. **`Qualified` needs a kernel CI can run.** Hosted runners choose their own
   kernel, so the existing 6.18 measurement cannot become a record there
   (§13.2). Qualify on whatever kernel the runner has and accept re-soaking
   whenever the image moves, or provide a runner with a pinned kernel?
4. **Testing old systems needs outside images.** QEMU with old kernels, BSD
   installs or old Windows means downloading and trusting system images.
   They are not crates, but they are a supply chain. Allowed, and from where?
5. **Below the Rust toolchain's floor.** Going older than the toolchain's own
   minimum versions needs a `no_std` Linux backend, lower-tier targets, or an
   older pinned toolchain. Is any of those in scope?
6. **The browser and D10.** Read strictly, D10 also rules out `wasm-bindgen`
   and `js-sys`, which many packages in this repository already use. This
   spec takes the strict reading: the application passes a byte buffer and
   the crate imports nothing. Confirm, or is using the already-present
   binding crates acceptable there?
7. **Windows on Server images.** Tier 1 for "Windows 10 and 11" would rest on
   hosted Windows Server runners. Is that sufficient to call them Tier 1?
8. **VOS.** §9.10 proposes that the VOS file-system server's client contract
   cite this document, and lists ten properties (K-1 to K-10) for its
   interface. Should that be raised as a VOS backlog row now?
