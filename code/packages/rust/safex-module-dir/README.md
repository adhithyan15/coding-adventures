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
before the load. A module replaced while it is being opened is refused, but
only without `allowing_hard_links`: that option drops the second look at the
name, and with it this refusal.

## What it does not cover

- Whoever can write in the directory chooses what is loaded. Use a
  `safex_lang::Lock`.
- The hard-link check does not close every way for an outside file to appear.
  Among the others:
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
  been run on macOS only.
