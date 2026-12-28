# unix-tools

A collection of classic POSIX Unix utilities reimplemented in TypeScript, built on top of the `cli-builder` package from this monorepo.

## Purpose

This package serves as both a practical set of command-line tools and a learning exercise in how real Unix utilities work under the hood. Each tool is implemented as a standalone TypeScript module that uses CLI Builder for argument parsing, so the source code focuses purely on business logic.

## Available Tools

### pwd

Print the absolute pathname of the current working directory.

```bash
npx tsx src/pwd.ts          # logical path (default)
npx tsx src/pwd.ts -P       # physical path (resolve symlinks)
npx tsx src/pwd.ts --help   # show usage
```

### sort

Sort, check or merge lines.

```bash
npx tsx src/sort.ts -t : -k3,3n /etc/passwd   # by the third field, as a number
npx tsx src/sort.ts -c names                  # check the order; -C is silent
npx tsx src/sort.ts -m a.sorted b.sorted      # merge, without sorting
npx tsx src/sort.ts -o data data              # in place
```

- Order is that of the C locale: by byte. Input need not be UTF-8, and every
  byte comes out as it went in.
- Exit status is 0, or 1 when `-c` or `-C` finds disorder, or 2 for trouble (a
  bad command line, an unreadable input, a failed output).
- `-o FILE`, where `FILE` is new, or a regular file of your own with one name,
  writes a temporary file beside it and renames that over it, so a failure
  leaves `FILE` as it was. Permission bits are kept, and the group where
  permitted;
  set-user-ID and set-group-ID are always cleared. ACLs and extended
  attributes are not copied (group-write stays as the mode bits say, which
  under an ACL can be more than the group had), and the directory must be
  writable. A signal such as Ctrl-C part way can leave a `.sort-*.tmp` file.
- Any other `FILE` (another user's file, so that the kernel's
  `fs.protected_regular` still applies; a symbolic link, a hard-linked file, a device, a FIFO,
  `/dev/stdout`) is written in place, as GNU does, so it is not atomic: a
  failure can leave it cut short.
- `--check=quiet` and the `R` key option are not supported, and are refused.

### ln

```bash
npx tsx src/ln.ts -sfn v2 current   # retargets the link "current"
```

`-f` never removes the destination first. It makes the new link under a
temporary name beside it (`.NAME.ln-RANDOM`) and renames that over it, so a
failure (another device, a full disk, no permission) leaves the old entry as it
was. A process killed in between leaves the temporary link behind. With `-n`,
a destination that is a link to a directory is itself replaced.

A directory operand is entered once: `ln -sf x d` makes `d/x`. If `d/x` is
already a directory, `-f` fails with "cannot overwrite directory"; if it is a
link to a directory, the link itself is replaced, with or without `-n`. The
one-operand form (`ln -sf sub/x`) treats `./x` the same way. All as GNU does,
except that the self-link check below still applies: `ln -sf x d` with `d/x`
present is refused, since `d/x -> x` would point at itself. Give the target as
it is read from `d` (`ln -sf ../x d`). The refusal also covers a `d/x` that is a
regular file: GNU replaces it with a link to itself and its contents are lost;
this tool refuses and keeps the file.

`-f` also never replaces what the link is made from: `ln -f d/g d` and
`ln -sf d/g d/.` fail with "are the same file" and change nothing.

**Deliberate divergence from GNU:** `ln -f` refuses a destination that is
another hard link to the source. GNU allows it and loses no data; this tool
compares device and inode only, and fails closed.

### realpath

Print the resolved absolute name of each file.

```bash
npx tsx src/realpath.ts l/..      # l -> deep/sub:  .../deep
npx tsx src/realpath.ts -s l/..   # text only:      the directory holding l
npx tsx src/realpath.ts -m a/b    # a/b need not exist
```

A symbolic link is followed *before* a later `..` is applied, as the kernel
does. `-s` removes `..` from the text instead. `-m` resolves what exists, as
GNU does, and treats `..` as text only across the part that is missing. With
neither `-m` nor `-e`, only the last component may be missing; `-e` wants them
all. An empty name is an error, also as `--relative-to` or `--relative-base`.

### du

```bash
npx tsx src/du.ts dir           # every directory, each with what is under it
npx tsx src/du.ts -a -d 1 dir   # files too, one level down
npx tsx src/du.ts -s dir        # the total alone
```

Which entries are listed, and which options are refused, follow GNU. The sizes
do not: they are apparent sizes (file lengths), not disk blocks used.

### tar

Create, list and extract tar archives.

```bash
npx tsx src/tar.ts -cf archive.tar docs        # create
npx tsx src/tar.ts -tf archive.tar             # list
npx tsx src/tar.ts -xf archive.tar -C outdir   # extract
```

`-c` stores a symbolic link as a link (GNU tar's default) and never follows
it. The result is a valid tar archive, but `unix-tools` will not extract one
that contains links; GNU or BSD tar will (see #23044). `-c` also fails, rather
than truncate or alter anything, on a name or link target that is longer than
100 bytes or is not ASCII (it does not split a name into ustar's `prefix`
field). Long names and UTF-8 are tracked in #23044.

`-t` and `-x` read a ustar `prefix` and `name` as one path, and apply every
check below to the joined name. A header with something in the prefix field
but not the ustar magic is refused; GNU's incremental (`-g`) archives are such.

GNU long names (`L`, `K`) and pax headers (`x`, `g`) are not read. `-x` rejects
the whole archive. `-t` reports each one and exits 2, without reading what is
in it: after `L` or `K` it leaves out the next entry's name, and at a pax
header (`x`, `X`, `g`) the listing stops, since a pax size says where every
later header is.

**So GNU pax archives (`--format=posix`) and `git archive` tarballs list
nothing, and do not extract, until #23044.**

`-C DIR` is read as the kernel reads it: with `l -> deep/sub`, `-C l/..` is
`deep`, not the directory that holds `l` (#24031). `-x` creates `DIR` if it is
missing, but does not follow a link that leads nowhere.

These options are accepted by the parser but not implemented, and are refused
with exit status 2: `-r`, `-u`, `-z`, `-j`, `-J`, `-h`/`--dereference`,
`--exclude`, `--wildcards`. Use `--help`, not `-h`, for help.

New files get the archive's `0777` permission bits, less your umask.

### Headers that do not add up

`-t` and `-x` believe a header only if its checksum holds (the unsigned sum, or
the old signed one) and every number in it reads exactly: octal, or GNU's
base-256 for values octal cannot hold, from 0 to 2^53 - 1. A modification time
may be negative (a file from before 1970), down to -(2^53 - 1); `-x` does not
apply times. They also refuse

- a size larger than what is left of the archive;
- a size on a hard link, symbolic link, device, directory or FIFO, after which
  no data is stored (GNU ignores such a size; believing it would skip members);
- a single zero block followed by anything but zeros (two end the archive);
- an archive that ends part way through a header.

`-x` then writes nothing. `-t` lists what comes before, says why it stopped and
exits 2. This is stricter than GNU tar, which skips ahead to the next good
header.

`-c` writes octal only, so it refuses (exit 2, no archive) a value that does
not fit its field: a time before 1970, which `-t` and `-x` accept from other
programs' archives, or a user or group ID above 2097151.

### What `-x` refuses

An archive is untrusted input, so `-x` checks it before writing anything, and
rejects the whole archive (exit status 2, nothing written) if:

- any entry is not a regular file or a directory: hard and symbolic links (even
  ones pointing inside the output directory), devices, FIFOs, GNU long-name
  and sparse headers, PAX headers (`git archive` writes one) and unknown types;
- an entry to be extracted is absolute, or has a `..` segment, a backslash, a
  drive letter or a NUL byte;
- an entry would be written through, or onto, a symbolic link already on disk.

An existing file is replaced by a new one, not overwritten in place, so other
hard links to it keep their contents. With `-p`, only the `0777` permission
bits are applied, and the output directory's own mode is never changed.

Only those safety refusals are all-or-nothing. An ordinary filesystem conflict
stops the run part way: for the entries `first`, `a` and `a/b`, `first` and `a`
are written, then `a/b` fails with `EEXIST` because `a` is a file. What was
written stays, inside the output directory.

This is stricter than GNU tar, which strips a leading `/` and carries on. The
output directory given to `-C` may itself be a link. The checks do not defend
against another process changing the output directory *during* extraction.

The rules live in `src/tar-safety.ts`; `tar.ts` supplies the one filesystem
question they ask through a small `PathInspector` interface (a hand-written
bridge, to be generated from capability contracts).

### df, uniq, md5sum, sha256sum

```bash
npx tsx src/df.ts -t ext4 --total -h          # one type, with a total line
npx tsx src/df.ts -i /                        # inodes instead of blocks
npx tsx src/uniq.ts --all-repeated=separate f # every duplicate, groups apart
npx tsx src/sha256sum.ts -c SHA256SUMS        # fails if the list is empty
```

`df` runs the system `df`, with no shell. `-P` and `-h`/`-H` work everywhere.
`-a`, `-i`, `-B`, `-l`, `-t`, `-x`, `-T` and `--total` are GNU/BusyBox
spellings: outside Linux they are refused (exit 1), and where the system `df`
lacks one, its error is passed on. As in GNU, the last of `-B`, `-h` and `-H`
wins.

`uniq -D` (`--all-repeated[=none|prepend|separate]`) prints every duplicated
line. With `-u` it leaves out the last line of each group, and with `-c` it is
an error, as in GNU.

`md5sum -c` and `sha256sum -c` exit 1 on a list that holds no properly
formatted checksum line, even under `--status`: nothing was verified.

In a list, lines starting with `#` are comments. A file name holding a newline,
carriage return or backslash is written escaped, on a line starting with `\`,
as GNU does, so `-c` can read it back. `-c` escapes control characters in
everything it prints from a list.

As in GNU, `-c` reads standard input for an entry named `-` (never the file
`./-`; in a list that came from standard input, however it is spelt (`-`,
`/dev/stdin`, a link to it), the line is badly formatted),
prints `name: FAILED open or read` for a file it cannot read, and ends each
list with `WARNING:` counts of bad lines, unreadable files and mismatches.

If it cannot be told whether a named list is standard input (`fstat(0)`
fails), an entry named `-` is `FAILED open or read` and the run fails, with or
without `--strict`; the list itself is still read from the path named.

Listed names are kept as bytes, so the file opened is exactly the one the list
names. A name that is not UTF-8 is shown as `\xNN` in the report (`$'\351'` in a
message), and on Windows, which
cannot hold one, it is refused. (Names given on the command line are still
decoded by Node as UTF-8.)

## How It Fits in the Stack

```
unix-tools (this package)
  └── cli-builder        (argument parsing, help generation)
       └── state-machine (tokenizer engine)
       └── directed-graph (dependency resolution)
```

Each tool has a corresponding `.json` spec file (e.g., `pwd.json`) that declaratively defines its CLI interface -- flags, arguments, mutual exclusivity groups, and help text. CLI Builder reads the spec and handles all parsing and validation.

## Adding a New Tool

1. Create a JSON spec file (e.g., `ls.json`) describing the CLI interface.
2. Create a TypeScript source file (e.g., `src/ls.ts`) that exports `run(host)`
   and ends with `runAsTool(import.meta.url, run);`. Add it to the list in
   `tests/entry.test.ts`.
3. Add a script entry in `package.json`.
4. Update the BUILD file to run the new tool.

### cp, mv, chmod, chown, split

These change files, so they follow the safety contract in
`code/specs/unix-tools-roadmap.md` (#23066): a file is never copied or moved
onto itself, no directory tree is removed to make way for another, traversal
follows no symbolic link, and nothing is written through one.

```bash
npx tsx src/cp.ts -R docs backup       # merge; links are copied as links
npx tsx src/mv.ts -n draft final       # never replaces "final"
npx tsx src/chmod.ts -R u+w docs       # links inside the tree are skipped
npx tsx src/chown.ts -R 1000:1000 docs # numeric IDs only
npx tsx src/split.ts -l 100 log part-  # never overwrites "log"
```

They need Linux (`/proc/self/fd`); on macOS and Windows they refuse with exit
status 2 after answering `--help` and `--version`. Options they do not implement are
refused too: `cp -a -i -l -s --preserve --no-preserve` and `-R -L`, `mv -i`,
`chmod --reference`, `chown --reference`, `-R --dereference` and `OWNER:`.
`split` streams its input, so size is no limit. It reads regular files and
standard input, not named FIFOs or devices; `-n` needs a regular file; `-a` is
at most 32; and it writes through no link.

The first `--` ends the options even after `chmod`'s mode or `chown`'s owner.
`chmod -x f` and other modes starting with `-` work, as in GNU: `-R -c -f -v`
are options, `-r` is the mode "remove read".

`chmod`'s mode arithmetic is compared with a recording of GNU chmod
(`tests/fixtures/chmod-gnu-oracle.json`); the tests never run the host's chmod.
To record again on a Linux machine with GNU coreutils:
`node scripts/record-chmod-oracle.mjs > tests/fixtures/chmod-gnu-oracle.json`.

Those two read options only before that first operand, so a later word starting
with `-` (before any `--`) is refused: put options first, or write `./-name`.
`cp`, `mv` and `split` read options anywhere, as GNU does; protect glob results
with `--`.

On vfat, exfat, NTFS or root-squashed NFS, where a new directory cannot be made
private, `cp -R` into a new directory and `mv` across devices abort and leave
the source alone.
A file name that is not valid UTF-8 (or contains U+FFFD) is refused, because it
could not be passed back to the system unchanged. Names in messages
are quoted (see "Names on a terminal"). `/proc/self/fd` is checked at start-up. `cp`, and `mv` across devices, refuse devices,
FIFOs and sockets.
Very deep trees can run out of file descriptors, which stops the run safely.

Each tool exports `run(argv, io, openFs, exit)` (`src/tool-io.ts`) and touches
only what it is given. `src/node-io.ts` plugs in the real process, and
`src/node-safe-fs.ts` is the host implementation of `SafeFs` (`src/safe-fs.ts`).
These are hand-written bridges, to be generated from capability contracts.

`xargs` refuses `-p`, `-E`, `-L`, `-P`, `-s` and `-x`, and `grep` refuses `-e`
and `-f`, rather than ignore them.

`env` and `xargs` start programs directly, without a shell, so on Windows they
cannot run shell built-ins or `.cmd` files (`xargs` still handles `echo`).

## Running a tool in-process

Every other tool exports `run(host)`. `host` is a `ToolHost` (`src/tool-io.ts`):
the command line, the terminal, standard input, the environment, the working
directory, timers and the exit status. `tests/tool-run.test.ts` runs each tool
with a fake one. Their file and subprocess calls still use `node:fs` and
`node:child_process` directly.

Tools read standard input with `readStandardInput(tool, host, asText)` (or
`asBytes`). If it cannot be read or decoded, the reader writes `TOOL: -: reason`,
sets the status to 1 and returns null, which the tool has to deal with. `cmp`,
`comm`, `split`, `tar` and `xargs` reach standard input their own way.

The last line of each tool is `runAsTool(import.meta.url, run)` (or
`runAsProgram` for the five above), which runs it only if it is the program
named on the command line. Importing a tool does nothing. `tests/entry.test.ts`
reads each file's syntax tree and rejects anything else that acts on load, or
any mention of `process`.

## Names on a terminal

A file name may hold escape sequences, newlines or bidirectional controls.
`src/quote.ts` is the one place that decides how a name is shown:

- **Messages** always quote it, in GNU's `shell-escape` style:
  `cat: 'a'$'\033''b': No such file or directory`.
- **Listings** follow GNU: `ls` quotes only for a terminal; `tar -t`/`-v`,
  `xargs -t`, `diff` headers, `wc` (names with a newline) and `-v` messages
  always do; `df` writes `?`. `env` and `printenv` write what they are given.
- **Terminal only, unlike GNU:** `du`, `realpath`, `grep` (the file name
  before a match, and `-l`/`-L`), `head` and `tail` (`==> name <==`) and the
  name column of `md5sum` and `sha256sum` quote names when standard output is
  a terminal, `-z`/`-0` included. GNU writes them raw there too. A pipe or a
  file gets exactly the bytes GNU would write.
- **File contents** are never touched.

Unlike GNU in a UTF-8 locale, the bidirectional controls are escaped too.

## Endless input and failed writes

`/dev/zero` and the pipe from `yes` have no end. `src/input.ts` is the one
place input is read, and caps it at 256 MiB:

| Tools | Read | Refused past the cap |
|-------|------|----------------------|
| `grep` | a line at a time | one line, or a character device |
| `cmp`, `tee`, `md5sum`, `sha256sum`, `cat` without options | a piece at a time | a character device |
| `head` | until it has enough | unless it is a regular file, or enough came |
| `sort`, `join`, `comm`, `paste`, `uniq`, `diff` | whole | any input |
| `cat` with options, `cut`, `expand`, `fold`, `nl`, `rev`, `tail`, `tr`, `unexpand`, `wc`, `tar`, `xargs`, `-c` lists and the files they name | whole | anything but a regular file |

The error is `tool: NAME: input too large`, with status 2. `join` also stops at
ten million pairs, or 256 MiB of output. Other caps can be set only where the
`ToolHost` is built (`limits`); no variable or option changes them. The cap
counts bytes, so very many very short lines can still run out of memory first.

A pipe longer than 256 MiB is refused by the tools that hold it whole. A line
is what `grep` holds, so it searches a pipe of any length.

Reading a piece at a time means a file can be fed its own copy (`cat s >> s`),
which would end only with a full disk:

| Command | What happens |
|---------|--------------|
| `cat s >> s`, `cat < s >> s` | refused, as in GNU: `input file is output file`, status 1 |
| `grep a s >> s` | refused, as in GNU: `input file is also the output`, status 2 (not with `-c`, `-l`, `-L`, `-m 1`) |
| `tee -a s < s`, `tee < s >> s` | what `s` held is copied once. GNU copies for ever |
| `cmp -l s t >> s` | `s` is read only as far as it went to begin with |

`df` and `xargs`'s `echo` are looked for on `PATH`, absolute entries only. With
no `PATH` at all, `/bin` and `/usr/bin` are searched, as `execvp` does.

When the reader of standard output goes away, a tool leaves silently with
status 141, which is what a shell shows for GNU's. Any other failed write is
`tool: write error: why` and status 1. `src/output.ts` writes straight to the
descriptor for this: Node would queue an endless output in memory and hear of
the failure only afterwards.

## Reading the command line

A tool takes `Parser` from `src/unix-parser.ts` and reads the result with
`operands(result)` (positional arguments, by their spec ids) and
`flagValues(result)`; `givenFlags(result)` says which flags were typed rather
than defaulted. Do not name the result's fields directly: a misspelled
one once made twelve tools ignore their file arguments (#23043).

`npx tsc --noEmit` type-checks the sources.

## File names that are not UTF-8

Node decodes a command line as UTF-8 and puts U+FFFD where the bytes are not, so
`rm $'caf\xe9'` would arrive naming a different file, `caf<U+FFFD>`. Every tool
refuses such a name, on every platform, before it opens, creates or changes
anything (#24007):

```
rm: unsupported file name (not UTF-8): 'caf\u{FFFD}'
```

The exit status is the tool's usual one for a usage error. A file whose name
really contains U+FFFD is refused too, because the two cannot be told apart.

The check is in `Parser.parse()` (`src/unix-parser.ts`). It covers every operand
and string option except the text ones listed in `TEXT_OPERANDS`, such as what
`echo` prints or `grep`'s pattern. So it covers `sort -o`, `tar -f`, `-C` and
`--exclude`, `split`'s prefix and suffix, `-t DIR`, `--reference`,
`touch -r`, `xargs -a`, and the words `env` and `xargs` hand to another program.

`xargs -d` is checked too. A raw delimiter byte would be decoded to U+FFFD, and
so would every invalid byte of standard input, splitting names where the caller
did not.

The working directory is decoded the same way. Inside `caf\xe9.d`, a path built
from it leads into a look-alike `caf<U+FFFD>.d`. So:

| Tool | In such a directory |
|------|---------------------|
| `env` | refused while `PWD` holds the name, as a shell's `cd` leaves it; with `-u PWD -u OLDPWD` the program runs in the real directory |
| `tar -c`, `-x` | refused unless `-C` is absolute |
| `realpath` | refuses a relative operand, `--relative-to` or `--relative-base` |
| `pwd` | refused |

`realpath`, `pwd` and `tar -x` also refuse when a symbolic link leads to a name
that is not UTF-8. The other tools hand relative paths to the kernel, which
resolves them in the right directory.

Those three follow links with `fs.realpathSync.native`, which works on the
names' bytes and decodes once. Plain `realpathSync` decodes each link target
and walks on, so a link inside a look-alike could lead it to a path with no
U+FFFD left to see.

## Names read as data

A name can also come from standard input, a directory or an archive, and is
decoded the same lossy way there. One that comes out holding U+FFFD is refused,
with the same escaped message, and nothing is done to it or to its look-alike
(#24028). A name that really holds U+FFFD is refused too.

| Where the name comes from | What happens | Exit |
|---------------------------|--------------|------|
| `xargs` standard input, `-a FILE` | every item is read first; nothing is run | 1 |
| `tar -c`: directory entry or link target | the run stops; no archive is written | 2 |
| `tar -x`: member name | the whole archive is rejected, selected or not | 2 |
| `tar -t`: member name | reported and not listed; the rest are | 2 |
| `du`, `ls`: directory entry | reported and left out, so `du` totals omit it | 1 |
| `diff`, `diff -r`: directory entry | reported; the rest are compared | 2 |
| `cp -R`, `mv` across devices | that source stops there; `mv` keeps the source | 1 |
| `chmod -R`, `chown -R` | reported and skipped | 1 |

`tar -x` and `-t` read header names as UTF-8, so a UTF-8 name is written and
listed exactly. (`-c` still stores ASCII names only, #23044.) `rm -r` is not in
the table: Node (checked on 22) removes a tree
by its names' bytes.

The environment is decoded the same way, and a program that is started
receives it re-encoded, then reads much of it as names: `PATH`, `LD_*`,
`BASH_ENV`, `PYTHONPATH` and so on. So `env`, `xargs` and `df` start
**nothing** when any variable the program would get holds U+FFFD, in its name
or its value (status 126; `df` exits 1). The message names the variable and
does not print its value:

```
env: unsupported environment variable (not UTF-8): 'LD_LIBRARY_PATH'
```

There is no list of harmless variables, so an unrelated one that is not UTF-8
stops these tools too. `env` judges the final environment, after `-i`, `-u` and
the assignments, so `env -u VAR`, `env VAR=clean` and `env -i` still run.
Printing the environment (`env`, `printenv`) starts nothing and is unchanged.

One consequence: in a directory whose name is not UTF-8 a shell exports that
name as `PWD` (and `OLDPWD` after leaving it), so `xargs` and `df` refuse
there until those are unset.

`id` and `groups` run `/usr/bin/id` or `/bin/id` directly, with no shell, no
`PATH` lookup and nothing of the caller's environment (only `LC_ALL=C`). No
tool hands a command to a shell.

Recovering the original bytes, so that such files can be used and not only
refused, is a possible future enhancement.

## Development

```bash
npm install
npx tsx src/pwd.ts
```

A test that starts a real process does so with `spawnReal` from
`tests/real-cli.ts`, never with `node:child_process` (a test enforces this).
The child gets `PATH=/usr/local/bin:/usr/bin:/bin`, `HOME` set to the
directory it runs in, `LC_ALL=C`, `TZ=UTC` and what the case passes; nothing
is inherited from your shell except `SystemRoot` on Windows.

Tests of `df` give it a fake system df with fixed output (`run(host, systemDf)`),
so your mounts and your `PATH` play no part. The few that run the real one
start it with `spawnReal`.
