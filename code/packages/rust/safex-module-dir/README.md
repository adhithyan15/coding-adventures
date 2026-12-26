# safex-module-dir

The directory module loader for [SafeX](../safex-lang/README.md)
([SAFEX23](../../../specs/SAFEX23-snippets-and-modules.md) §7.3): the one SafeX
module package that touches the file system.

## Where it sits

```text
your application      chooses the directory, injects the loader
  |-- safex-module-dir   this crate: module name -> bytes, read-only
  `-- safex-lang         asks a ModuleLoader for names; holds no authority
```

## Use

```rust,no_run
use safex_lang::{compile_with, Modules, Options, Parameters};
use safex_module_dir::DirectoryLoader;

let loader = DirectoryLoader::open("patterns")?; // reads patterns/<id>.safex
let pattern = compile_with(
    "use date from \"acme/dates\"\npattern p:\n    whole text\n    date\n",
    None,
    &Parameters::new(),
    &Options::default(),
    &Modules::from_loader(&loader),
)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

## What it grants

Read access to regular `.safex` files beneath one directory, named by module
ID. The directory is opened once; every symbolic link below it is refused; the
opened handle is what is checked and read; reads stop at `max_bytes + 1`. A
file with more than one name (a hard link) is refused unless you opt out with
`allowing_hard_links`. What is checked: after the open, the name must still mean
the same device and inode as the open handle, and that file must have exactly
one name (`nlink == 1`) at load time. Nothing is said about names the file had
before the load.

A rename over a name is not one step to an onlooker: the kernel takes the old
file's link count down first and switches the name afterwards, and in between
an outside file looks like a module with one name. So between asking the handle
and asking the name the loader reads the directory, which on Linux 6.18 with
ext4 was observed to wait for a rename in progress to finish. After a second
such read it asks the handle again and refuses a file whose change time has
moved (it may have been linked in a second time). What is read (one buffer of
entries) is discarded; nothing is listed.

Reading the directory uses a permission the loader already needed: every
directory on the way to a module was already opened for reading. No authority
of the operating system's file permissions is widened. Only the declared
`fs`/`list` capability is new. A system-call filter (seccomp) must allow
`getdents64`, which the loader did not call before.

A module replaced or re-stamped while it is being opened is refused, but only
without `allowing_hard_links`: that option drops all of these looks.

| Look | Asked of | Refuses |
|------|----------|---------|
| `fstat` | the open handle | not a regular file; more than one name |
| read the directory | the module's directory | (observed on Linux 6.18, ext4: waits for a rename in progress) |
| `stat` | the name | the name means another file, or the file has another name |
| read the directory | the module's directory | (as above, so that the rename has stamped the file) |
| `fstat` again | the open handle | a second name; a change time that moved |

## What it does not cover

- Whoever can write in the directory chooses what is loaded. Use a
  `safex_lang::Lock`.
- The hard-link check does not close every way for an outside file to appear.
  Among the others:
  - A writer racing the load. Before the directory was read between the looks,
    1 to 14 loads in 4000 returned the outside file on Linux 6.18 (ext4);
    with it, none in 2.4 million loads (40 runs of 30,000 for each of two writers), one that
    renames over the name and one that unlinks and links it again. That is a
    measurement of two writers on one system and not a proof. The link count
    and the change time are not updated as one, and a look can fall between
    them. The wait relies on the kernel holding the directory's lock for the
    whole rename and taking it to read the directory. That was observed on
    Linux 6.18 with ext4; it is a detail of the kernel and not an interface,
    and work to relax it has been done upstream. The canary is the test
    `swapping_in_a_hard_link_cannot_leak`: run it alone, in release mode, many
    times, after a change of kernel or file system. xfs, btrfs, tmpfs and
    overlayfs are untested, as are other kernels. Only the first wait is
    measured: a loader without the second wait, or one that judges its first
    look twice, passed every race run, so those two steps are argued and held
    by deterministic tests of the order of the looks. The change-time look
    relies on every link, unlink and rename stamping a new time; with coarse
    time stamps (Linux before 6.13, some file systems after) a file linked in
    again within one tick passes it. The refusals are friction, and the rule
    stays: no untrusted writer below the root.
  - A file system mounted under the root, bind mounts included, is followed.
  - An outside file whose original name is later removed or replaced becomes
    loadable through a link made earlier. While any other name outside the
    root exists the load is `HardLinked`. Once the **last** such name is gone
    (the file is saved atomically, deleted or rotated away), the link under
    the root is the old file's only name, and it loads with the old contents.
    No race is needed, and the loader cannot detect it.
- On a case-insensitive file system, `a` also opens `A.safex`.
- The root path you pass is followed as given.
- No timeout: a hung network file system hangs the compilation.
- Unix only. Elsewhere `open` fails rather than guess. The attack tests have
  been run on macOS and on Linux (ext4); the hard-link race was found, and its
  fix measured, on Linux only.
