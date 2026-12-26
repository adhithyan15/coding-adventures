# CMP12 — TAR (USTAR and PAX), with safe extraction

**Status:** design only. No implementation exists yet.
**Work item:** [#22979](https://github.com/adhithyan15/coding-adventures/issues/22979).
**First lane:** TypeScript, `@coding-adventures/tar`. Other languages follow later.
**Related:** [CMP09](CMP09-zip.md) (the other archive container),
[VER35c](VER35c-artifact-inspection.md) (the repository's bounded tar profile,
whose rules and bounds this spec reuses),
[VER00 §8.6.4](VER00-verified-shipping-program.md) (libraries take capabilities
as arguments), [Spec 13](13-capability-security.md).

## 1. Why, and what this package is

A tar archive is a list of files written one after another: a 512-byte label,
then the bytes, padded to 512, then the next label. The format is easy to read.
*Extracting* it safely is not, because the archive chooses file names, link
targets, sizes and types, and an attacker writes the archive.

The third-party npm `tar` package has had a long run of advisories, almost all
in that second part (§7). This package owns the format and the extraction rules.
Its central choice is to **refuse** rather than to repair: it never rewrites a
hostile name into a harmless one, never skips a bad entry and carries on, and
has no lenient mode.

It is three things:

1. a **pure core**: bytes in, entries out; entries in, bytes out;
2. an **extraction policy**, also pure, that drives
3. a **narrow filesystem capability** injected by the caller.

The core imports nothing from `node:`. It uses `Uint8Array`, not `Buffer`.

## 2. The format

### 2.1 Blocks

```
┌────────────┬──────────────┬────────────┬─────┬────────────┬────────────┐
│ header 512 │ data + pad   │ header 512 │ ... │ 512 zeros  │ 512 zeros  │
└────────────┴──────────────┴────────────┴─────┴────────────┴────────────┘
```

Data is padded with zero bytes to a multiple of 512. Two zero blocks end the
archive. After them only zero bytes may follow.

### 2.2 USTAR header

| Offset | Size | Field | Encoding |
|---:|---:|---|---|
| 0 | 100 | name | text |
| 100 | 8 | mode | number |
| 108 | 8 | uid | number |
| 116 | 8 | gid | number |
| 124 | 12 | size | number |
| 136 | 12 | mtime | number |
| 148 | 8 | chksum | number |
| 156 | 1 | typeflag | one byte |
| 157 | 100 | linkname | text |
| 257 | 6 | magic | `ustar\0` |
| 263 | 2 | version | `00` |
| 265 | 32 | uname | text |
| 297 | 32 | gname | text |
| 329 | 8 | devmajor | number |
| 337 | 8 | devminor | number |
| 345 | 155 | prefix | text |

Two layouts are recognised: POSIX (`ustar\0` + `00`) and GNU (`ustar␠␠\0`).
In the GNU layout the bytes at 345 are *not* a path prefix and are ignored.
Anything else, including pre-POSIX V7 headers, is refused.

**Text fields** hold the bytes up to the first NUL, or the whole field. Every
byte after the first NUL must also be NUL. Text is strict UTF-8 (a fatal
decoder, BOM not stripped). Nothing is silently truncated.

**Numbers** come in two encodings.

- *Octal:* optional leading spaces, one or more digits `0`–`7`, then only NUL or
  space. `8`, `9`, signs and letters are errors. An all-blank field is an error
  for `size` and `chksum`, and zero elsewhere (some writers leave device fields
  blank).
- *Base-256* (GNU): first byte `0x80` (non-negative) or `0xFF` (negative), the
  rest big-endian two's complement. It is accumulated in `bigint` and converted
  only after a range check. Negative values are allowed for `mtime` only.

Every number must satisfy `|n| <= Number.MAX_SAFE_INTEGER` and its own limit.

**Checksum.** The unsigned sum of the 512 header bytes, with the chksum field
counted as eight spaces. It is verified before any other field is interpreted.
The historical signed-byte sum is not accepted. A checksum catches accidents;
it is not authentication.

### 2.3 Entry types

| typeflag | Meaning | Read | Write |
|---|---|---|---|
| `0`, NUL | regular file | yes (a NUL-typed name ending in `/` is refused) | `0` |
| `5` | directory | yes | yes |
| `2` | symbolic link | yielded; extraction refuses by default | yes |
| `1` | hard link | yielded; extraction refuses by default | yes |
| `x` | PAX extended header, next entry | yes | when needed |
| `g` | PAX global header | yes, restricted | never |
| `L`, `K` | GNU long name, long link | yes | never (PAX instead) |
| `3`, `4`, `6` | char device, block device, FIFO | **refused** | never |
| `7`, `S`, `V`, `M`, `D`, others | contiguous, sparse, volume, multivolume, dumpdir, unknown | **refused** | never |

A directory, symlink or hard link must have `size == 0`.

### 2.4 PAX

The payload of an `x` or `g` header is a sequence of records:

```
<length> <key>=<value>\n
```

`<length>` is the decimal byte length of the **whole record**, including its own
digits, the space and the newline. Parsing is **length-delimited**: take
`length` bytes, require the last to be `\n`, split at the first `=`. The payload
is never split on newlines. Records must consume the payload exactly. A key may
appear once per header.

| Key | Accepted value |
|---|---|
| `path`, `linkpath` | UTF-8 text, then the path rules of §4.1. NUL is an error |
| `size` | `[0-9]+`, within safe-integer range |
| `uid`, `gid` | `[0-9]+`, within safe-integer range |
| `mtime`, `atime`, `ctime` | `-?[0-9]+(\.[0-9]+)?`, finite; fraction truncated |
| `uname`, `gname` | UTF-8 text without NUL |
| `GNU.sparse.*` | **refused** (it changes what the data bytes mean) |
| any other key | ignored, but counted against the metadata limits (§8 Q4) |

Values stay strings until the key's own rule converts them. `Infinity`, `NaN`,
hex and exponent forms never match. Records live in a `Map`, never in a plain
object, and no header key ever becomes a property name. Public header objects
have a fixed set of fields.

**Global headers** may set only `mtime`, `atime`, `ctime`, `uid`, `gid`,
`uname`, `gname` and `comment`. A global `path`, `linkpath` or `size` is an
error. `charset` and `hdrcharset` are an error unless they name UTF-8.

### 2.5 Framing: one archive, one reading

Two parsers that disagree about where an entry starts let an attacker show one
file to a scanner and another to the extractor. These rules remove the choices.

- A metadata entry (`x`, `g`, `L`, `K`) takes its size from **its own** size
  field. A pending PAX or GNU override never applies to a metadata entry.
- Overrides apply to the next non-metadata entry only, then are cleared.
- Before one entry there is at most one `x`, one `L` and one `K`. `L` together
  with a PAX `path`, or `K` with a PAX `linkpath`, is a conflict and an error.
- Metadata with no following entry is an error.
- An `L`/`K` payload is one name, one final NUL, and no other NUL.
- Padding bytes must be zero.
- A single zero block followed by anything but another zero block is an error.
  Non-zero bytes after the end marker are an error, so concatenated archives
  are refused.
- End of input before the end marker is an error.

## 3. API

```ts
/** Read. Streaming; validates every header and name. */
function parse(
  source: ByteSource,                       // Iterable | AsyncIterable<Uint8Array>
  options?: { limits?: TarLimits },
): AsyncIterable<TarEntry>;

/** Extract through an injected capability. */
function extractTo(
  source: ByteSource,
  root: ExtractionDirectory,
  options?: ExtractOptions,
): Promise<ExtractReport>;

/** Write. Deterministic. */
function create(
  entries: Iterable<CreateEntry> | AsyncIterable<CreateEntry>,
  options?: { limits?: TarLimits },
): AsyncIterable<Uint8Array>;

interface TarEntry {
  readonly header: TarHeader;               // frozen, fixed fields
  readonly body: AsyncIterable<Uint8Array>; // empty unless header.type === "file"
}

interface TarHeader {
  readonly type: "file" | "directory" | "symlink" | "hardlink";
  readonly path: string;                    // already validated, §4.1
  readonly linkPath: string | null;
  readonly size: number;
  readonly mode: number;
  readonly uid: number;
  readonly gid: number;
  readonly uname: string;
  readonly gname: string;
  readonly mtime: number;                   // seconds
}

interface ExtractOptions {
  readonly limits?: TarLimits;
  readonly links?: "refuse" | "contained";  // default "refuse"
  readonly executableBit?: "ignore" | "apply"; // default "ignore"
  readonly mtime?: "ignore" | "apply";      // default "ignore"
}
```

`parse` is what "list" means: iterate and read headers. Rules:

- entries arrive in archive order;
- asking for the next entry discards whatever is left of the current body, and
  reading that old body afterwards is an error;
- every yielded chunk is a fresh copy of at most 64 KiB, so a source may reuse
  its buffers;
- memory held by the parser is bounded by one header block, one metadata
  payload, the global header map and one output chunk. It never allocates from a
  size the archive declares before that size passes a limit.

Inside, the parser is a synchronous push decoder (`push(chunk)`, `finish()`)
with no I/O. `parse` wraps it. Tests and fuzzing drive the decoder directly. It
is not part of the public surface.

`create` takes `file` entries with a declared `size` and `data` as
`Uint8Array` or `AsyncIterable<Uint8Array>`, and `directory`, `symlink` and
`hardlink` entries. A data length that differs from `size` is an error. Paths
pass the same validation as on read. Defaults make output reproducible: mtime 0,
uid and gid 0, empty owner names, mode `0644` for files and `0755` for
directories. It writes USTAR when every field fits, and a PAX `x` header only
for the fields that do not. Everything `create` emits, `parse` accepts under the
same limits.

**Errors** are `TarError { code, entryIndex }` with a closed set of codes:
`truncated`, `bad-checksum`, `bad-header`, `bad-number`, `bad-pax`,
`bad-framing`, `bad-path`, `unsupported-type`, `privileged-mode`,
`link-refused`, `collision`, `limit-exceeded`, `invalid-limit`,
`size-mismatch`, `root-not-empty`, `capability-failure`. Messages never
interpolate archive bytes or names.

## 4. Safety

### 4.1 Path rules

One function validates every `path` and `linkPath`, on read and on write. It
runs on the **final** name, after prefix, `L`/`K` and PAX have been applied.

A name is accepted only if all of these hold.

1. Non-empty, valid UTF-8, within `maxPathBytes`.
2. No NUL, no C0 or C1 control, no DEL.
3. No backslash. It is a separator on Windows and a letter elsewhere, and that
   difference is itself an attack.
4. No colon. This covers `C:\x`, drive-relative `C:x` and NTFS alternate
   streams (§8 Q3).
5. Does not start with `/` (so no absolute or UNC path).
6. Split on `/`: no empty component, no `.`, no `..`. A directory may end in one
   `/`. A *trailing* `/.` is therefore an error too.
7. Each component is within `maxComponentBytes`; the count is within
   `maxDepth`.

One concession for real archives: `tar -C dir .` writes `./` and `./a`. A
single leading `./` is removed before the rules apply, and the entry `./` itself
denotes the root (§8 Q2). Nothing else is normalised.

`extractTo` adds rules that depend on the destination, not on the format: no
component may end in a dot or space, or be a Windows device name (`CON`, `PRN`,
`AUX`, `NUL`, `COM0`–`COM9`, `LPT0`–`LPT9`, with or without an extension)
(§8 Q6).

All path work is iterative. Nothing recurses on attacker-chosen depth.

### 4.2 The filesystem capability

The extractor never sees a path string. It sees directory handles and single
component names.

```ts
/** Authority to add new things inside exactly one directory. */
interface ExtractionDirectory {
  isEmpty(): Promise<boolean>;
  createDirectory(name: string): Promise<void>;                  // fails if present
  openDirectory(name: string): Promise<ExtractionDirectory>;     // never follows a link
  createFile(name: string, executable: boolean): Promise<ExtractionFile>; // exclusive, no follow
  createSymlink(name: string, target: string): Promise<void>;    // fails if present
  createHardLink(name: string, sourceDir: ExtractionDirectory,
                 sourceName: string, identity: FileIdentity): Promise<void>;
  close(): Promise<void>;
}

interface ExtractionFile {
  readonly identity: FileIdentity;          // opaque; e.g. device and inode
  write(chunk: Uint8Array): Promise<void>;
  setModifiedTime(seconds: number): Promise<void>;
  close(): Promise<void>;
}
```

The interface has **no** delete, rename, truncate-existing, read, list, chown,
chmod or parent operation. What is absent cannot be abused. A handle names a
directory object, not a path prefix, and cannot be turned back into its parent.

Implementations **must** reject any name containing `/`, `\`, NUL, or equal to
`.` or `..`, even though the core never sends one, and must perform each
operation relative to the held directory object without following a link in the
final component.

The core package ships only the interface and an in-memory implementation for
tests. A native adapter is a **separate package**
(`@coding-adventures/tar-node-fs`), constructed at the application boundary. The
core has no default backend.

**Native feasibility.** `node:fs` has no `openat`. On Linux the adapter can hold
a directory descriptor and address a child as `/proc/self/fd/<fd>/<name>` with
`O_NOFOLLOW` (and `O_DIRECTORY`, `O_EXCL` as appropriate), which resolves
against the held directory even if its old path is renamed or replaced. This is
the technique [VER35c](VER35c-artifact-inspection.md) already relies on. macOS
and Windows have no equivalent in `node:fs`; the adapter **refuses** there
rather than fall back to path strings (§8 Q5). This relies on a trusted host and
procfs, and the adapter must prove both facilities before the first write.

### 4.3 Extraction policy

`extractTo` processes one entry at a time, fully awaited. There is no
concurrency, no job count, no path reservation table and no directory cache that
grants permission.

1. The root must be empty, otherwise `root-not-empty`. Nothing that existed
   before can be overwritten or followed (§8 Q1).
2. It keeps an in-memory tree of what **it** created. The tree can only cause a
   refusal; it never replaces a check by the capability.
3. A parent that the tree records as a file or link is refused. Missing parents
   are created, then opened with `openDirectory`.
4. Every file and directory is created exclusively. "Already exists" is fatal.
5. A repeated path is refused. The one exception is an explicit directory entry
   for a directory already implied by an earlier path (same spelling), once.
6. **Collision key.** For each component: drop default-ignorable code points,
   NFKD, upper-case, lower-case, NFKD (locale-independent). Two different
   spellings with one key among siblings are refused, so `ß`/`ss`,
   `ﬀ`/`ff`, `é` composed/decomposed and `A`/`a` collide. Filesystem folding
   tables differ from any fixed key, so this is the early refusal and **rule 4
   is the backstop**: the filesystem itself reports what the key missed.
7. `setuid`, `setgid` and sticky bits refuse the entry (`privileged-mode`). No
   option applies them. Devices and FIFOs never reach extraction (§2.3).
8. Mode is not applied: files are `0666` and directories `0777` less the
   process umask, as an ordinary create. `executableBit: "apply"` may mark a
   file executable. Owner, group, ACLs and xattrs are never applied. mtime is
   applied to files only if `mtime: "apply"`.

**Links.** By default any symlink or hard link fails with `link-refused`. With
`links: "contained"`:

- a **symlink target** passes §4.1 (relative, no `..`, no `.`). Symlinks are
  held back and created only after every file and directory exists, so nothing
  is ever written through one;
- a **hard link target** must name a regular file that this extraction already
  created. Not a directory, not a link, not a forward or self reference. The
  adapter checks the linked object's identity against the recorded one.

*Why link chains cannot escape.* The root started empty, so every link under it
is ours. Each symlink target only names something **below the directory that
holds the link**. Following one therefore moves downward, inside the root, and
any link met on the way again moves downward. No chain of downward steps leaves
the root. This is why `..` is refused outright rather than checked
lexically: `s1 -> .` followed by `s2 -> s1/../x` passes a lexical check and
escapes on disk.

**Failure.** The first violation stops extraction and throws. Deferred symlinks
are not created. Partial output remains, because the capability cannot delete.
Callers extract into a fresh staging directory and publish it only on success.

### 4.4 Threat model

Each row needs a test named with its CWE. "Twin" means a benign archive that
differs only in the hostile detail and must be accepted.

| Id | CWE | Attack | Defense | Required test |
|---|---|---|---|---|
| T1 | 22 | `../x`, `a/../../x`, `/etc/x`, `//host/share`, `C:\x`, `C:x`, `a\..\x`, trailing `/.` | §4.1 | each form via name, prefix, `L`, PAX `path`, and linkPath; twin |
| T2 | 158 | NUL in a ustar, GNU or PAX name | §2.2, §2.4, §4.1: error, never truncation | all three encodings |
| T3 | 59, 61 | symlink or hard link pointing outside | links refused; else §4.3 targets | absolute, `..`, drive, backslash targets |
| T4 | 59 | a link, then a file written through it | links refused; else symlinks deferred, file-over-non-directory refused | `d -> x` then `d/f`; hard link then same name again |
| T5 | 59 | link chains (`s1 -> .`, `s2 -> s1/..`) | no `..`; empty root; downward-only argument | property test over random link graphs on the fake filesystem: nothing resolves outside the root |
| T6 | 367 | a directory swapped for a link during extraction | handle-relative, no-follow, exclusive operations; no authority cache; sequential | fake filesystem that mutates between any two calls; Linux adapter race test |
| T7 | 409 | decompression bomb | core does not decompress; `maxArchiveBytes` counts every byte fed to the decoder and stops the source | endless zero source; endless entry source |
| T8 | 400, 770 | many entries, huge files, long names, huge or many PAX headers, deep paths | §5, checked before allocation | one test at each limit and one past it |
| T9 | 190 | octal or base-256 overflow; negative size | §2.2 | boundary values around `2^53`, `0xFF` size |
| T10 | 20 | bad or signed-only checksum, unknown magic | verified first | every header byte flipped |
| T11 | 436 | parser differential / file smuggling | §2.5 | PAX size before `x`, `g`, `L`, `K`; newline inside a value; data after end marker |
| T12 | 93 | newline injection forges a PAX record | length-delimited records | value containing `\n30 path=...` |
| T13 | 176 | Unicode names that the filesystem merges | §4.3 rules 6 and 4 | `ß`/`ss`, ligature, NFC/NFD, ignorable |
| T14 | 178 | case-insensitive collision, including between implied parents | same | `A/x` then `a/y`; `File`/`file` |
| T15 | 732, 250 | devices, FIFOs, setuid, ownership | §2.3, §4.3 rules 7 and 8 | each type and bit; report no chmod or chown reaches the capability |
| T16 | 1321 | PAX key `__proto__`, `constructor` | `Map`; fixed-shape headers | prototype unchanged, keys ignored |
| T17 | 674, 407 | recursion or quadratic path work on deep names | iterative; tree with per-component lookup; `maxDepth` | longest legal path; many siblings |
| T18 | 248, 835 | a crash that is not a `TarError`, a hang | total parser: every input ends in entries or `TarError`; every loop consumes input | fuzz harness |

## 5. Limits

`limits` follows the pattern of the SPICE netlist parser's `limits` option
(in flight, not yet on `main`): each field has a default and a ceiling in one
frozen table. A value
must be a whole number from 1 to its ceiling. `Infinity`, `NaN`, fractions,
zero and larger values throw `invalid-limit` before any input is read. There is
no "unlimited". Limits are read once, from own properties only.

| Limit | Default | Ceiling |
|---|---:|---:|
| `maxArchiveBytes` (all input bytes) | 512 MiB | 8 GiB |
| `maxEntryBytes` (one file) | 128 MiB | 8 GiB |
| `maxTotalBytes` (all file data) | 512 MiB | 8 GiB |
| `maxEntries` (headers, including metadata) | 20,000 | 1,000,000 |
| `maxPathBytes` | 1,024 | 4,096 |
| `maxComponentBytes` | 255 | 255 |
| `maxDepth` | 32 | 128 |
| `maxMetaBytes` (one `x`, `g`, `L`, `K` payload) | 64 KiB | 1 MiB |
| `maxTotalMetaBytes` (all of them) | 1 MiB | 16 MiB |
| `maxMetaRecords` (PAX records in total) | 40,000 | 1,000,000 |
| `maxPathNodes` (extraction tree, including implied parents) | 40,000 | 1,000,000 |

## 6. Testing

Coverage: at least 95% of lines and of branches, per source file.

- **Unit tests** for each field, type, framing rule and every row of §4.4.
- **Property tests** with `@coding-adventures/pbt` (no third-party library):
  `parse(create(e)) = e`; any chunking of an archive gives the same result;
  every accepted path, joined to any root, stays under it; a mutated valid
  archive yields entries or `TarError` and nothing else.
- **Fuzzing** with `@coding-adventures/fuzz` against the push decoder, and
  against `extractTo` on the in-memory filesystem. Seeds are the fixtures. The
  oracle: only `TarError` escapes, limits hold, nothing exists outside the root.
- **The fake filesystem** is an `ExtractionDirectory` that models inodes, hard
  links, symlink resolution as a kernel does it, and optional case or
  normalisation folding. It can inject a failure or a concurrent change before
  any call. It is passed in as an argument. No spies, no monkey patching
  ([CI-S16](CI-S16-no-monkey-patching.md)).
- **Negative controls.** The escape oracle must report an escape when a test
  drives the fake directly with a known-bad sequence, and a collision when the
  folding fake is given two merged names. Every hostile fixture has its twin, so
  a parser that rejects everything fails.
- **Fixtures.** Neutral JSON and binary cases under
  `code/specs/fixtures/tar-v1/`, produced by our own generator so their licence
  is ours. Third-party archives are optional: Go's `archive/tar` testdata
  (BSD-3-Clause) and libarchive's tests (mostly BSD-2-Clause) are candidates.
  **Neither licence has been checked file by file for this spec.** Before
  vendoring, check it, keep the licence text beside the files, and record source
  revision and SHA-256. Do not copy npm `tar`'s fixtures.
- **Interoperability.** Archives written by GNU tar, bsdtar and Python
  `tarfile` are committed as fixtures with the generating command and version.
  Tests do not spawn processes.

## 7. Advisory coverage for npm `tar`

Taken from the npm registry's bulk advisory endpoint for every published `tar`
version on 2026-12-26: 44 distinct advisories. The defense column is a design
claim based mainly on each advisory's title, weakness class and affected range;
only a few advisory texts were read. **The implementation must read each
advisory, add a regression fixture named after it, and correct this table.**

| Advisory | Short name | Defense |
|---|---|---|
| GHSA-3jfq-g458-7qm9 | absolute path sanitisation | §4.1.5 |
| GHSA-5955-9wpr-37jh | Windows relative path | §4.1.3, §4.1.4 |
| GHSA-8qq5-rm4j-mr97 | symlink poisoning, path sanitisation | §4.1 on linkPath; links refused |
| GHSA-gfjr-3jmm-4g9v | symlink overwrite | links refused; exclusive create |
| GHSA-j44m-qm6p-hp7m | overwrite through link | §4.3 rules 1, 4; hard link targets |
| GHSA-r628-mhmh-qjhw | directory cache poisoning | no authority cache; no replace or delete |
| GHSA-9r2w-394v-53qc | cache poisoning via symlinks | same; symlinks deferred |
| GHSA-qq89-hq3f-393p | cache poisoning via symlinks | same; collision key |
| GHSA-r6q2-hw4h-h46w | ligature collision race, APFS | §4.3 rule 6; sequential |
| GHSA-34x7-hfp2-rc4v | hard link traversal | hard link target must be our own file |
| GHSA-83g3-92jg-28cx | hard link escape via symlink chain | same; symlinks deferred |
| GHSA-qffp-2rhf-9h96 | drive-relative hard link | §4.1.4 |
| GHSA-9ppj-qmqm-q256 | drive-relative symlink | §4.1.4 |
| GHSA-mhqm-9wj8-w7r4 | nested symlink plus `..` | no `..` in targets |
| GHSA-jmj2-9c5q-vw73 | entry path ending `/.` | §4.1.6 |
| GHSA-hqgx-p3r3-2cfg | backslash differential | §4.1.3 |
| GHSA-gvrf-jx37-rjv5 | lexical `..` after symlink | no `..` in targets |
| GHSA-6wwr-g865-f46r | nested symlink target | downward-only links |
| GHSA-4pf9-5fpx-xmr6 | in-archive symlink chain | downward-only links |
| GHSA-3wwj-8j6r-q339 | chained symlinks | downward-only links |
| GHSA-wpwg-r92p-fjjh | incomplete NUL truncation | §2.2: NUL is never truncated around |
| GHSA-gvwx-54wh-qm9j | NUL in PAX path crashes | §2.4; `TarError` only |
| GHSA-w8wr-v893-vjvp | PAX numeric path type confusion | values are strings; per-key rules |
| GHSA-ph3c-p786-j4rp | `Infinity` PAX size | §2.4 `size` grammar |
| GHSA-rgjp-p5j7-w36x | PAX split on newlines | §2.4 length-delimited |
| GHSA-mpg7-vg3p-wc3m | newline record injection | §2.4 length-delimited; §4.1.2 |
| GHSA-ffhw-4r4q-5cwv | global PAX injects linkpath | §2.4 global allow-list |
| GHSA-vmf3-w455-68vh | PAX size on long-name header | §2.5 |
| GHSA-qv2w-fc3h-pm27 | PAX size on meta entries | §2.5 |
| GHSA-p96f-8xj2-g85p | reapplied PAX size | §2.5 |
| GHSA-8x88-c5mf-7j5w | negative size loops in replace | §2.2; no replace mode |
| GHSA-f5x3-32g6-xq36 | unbounded folder count | `maxDepth`, `maxPathNodes` |
| GHSA-23hp-3jrh-7fpw | unlimited input | `maxArchiveBytes`, `maxEntries` |
| GHSA-9239-v992-p74f | unbounded allocation | §3 memory bound |
| GHSA-9hmx-4f52-v64x | no backpressure; queued empty entries | pull-based iteration; `maxEntries` |
| GHSA-r292-9mhp-454m | recursion in member selection | no selector; iterative |
| GHSA-7c32-79xj-j3jp | path reservation exhaustion | no reservations |
| GHSA-xm6h-2993-3ch9 | quadratic on deep linkpath | `maxDepth`, `maxPathBytes`; iterative |
| GHSA-5qxq-cgm8-6j7r | deep symlink linkpath | same |
| GHSA-343g-5v7x-x325 | uncapped linkpath | same |
| GHSA-29xp-372q-xqph | uninitialised memory when file shrinks | stream input, no size from `stat`, short input is `truncated` |
| GHSA-25mm-r35j-6hgm | sync extract never completes after failure | one awaited loop; first failure rejects |
| GHSA-98v3-7xjr-fg83 | deadlock on self-related linkpath | no locks; self links refused |
| GHSA-72fp-85cc-g945 | crash on zstd magic | no compression detection |

## 8. Open questions

Each has a provisional rule above so the design is complete. The owner or
coordinator decides; the recommendation is this spec author's.

| # | Question | Provisional / recommended |
|---|---|---|
| Q1 | May extraction target a non-empty directory? | No. The containment argument depends on it. |
| Q2 | Accept a leading `./`? | Yes, that one form; common tar output is otherwise unreadable. |
| Q3 | Refuse every colon, including POSIX-legal names? | Yes at first. |
| Q4 | Unknown PAX keys (xattrs from bsdtar, `SCHILY.*`): ignore or refuse? | Ignore; none are applied. VER35c refuses them for release artifacts. |
| Q5 | macOS and Windows extraction adapter? | Refuse until a handle-relative native binding exists. A weaker path-based profile would need its own review. |
| Q6 | Windows-reserved names on Linux (`aux.c` is real)? | Refuse on extract at first; relax only with a named use. |
| Q7 | Is `links: "contained"` needed in the first release? `..` targets (as in `node_modules/.bin`) are refused. | Ship `"refuse"` only; add `"contained"` with a consumer. |
| Q8 | Issue #22979 says GNU long names are read-only; "read and write" was also requested. | Read only; the writer uses PAX. |
| Q9 | Should a repeated path mean "last one wins", as `tar -r` produces? | No; refuse. |
| Q10 | Should `parse` (listing) reject unsafe names, or report them? | Reject, so no consumer of `parse` can join a hostile path by accident. |
| Q11 | What `fs` target does the adapter manifest declare? The root is chosen by the caller. | Needs capability-review; hand-written bridge, to be generated from Warrant contracts. |

## 9. Migration

Surveyed on `origin/main` at `2dbdc523d6b`. **No code in the repository imports
npm `tar`**, so publishing this package removes it from nowhere by itself.

| Where | How `tar` arrives | Version | Action |
|---|---|---|---|
| `code/programs/mosaic/engram-app/npm/electron/package-lock.json` | `app-builder-lib` 25, `@electron/rebuild` 3, `node-gyp` 9, `cacache` 16 | 6.2.1 | patched-version stopgap now; goes when Engram leaves Electron (UI93) |
| `code/programs/typescript/engram-electron/package-lock.json` | `app-builder-lib` 26, `node-gyp` 12 | 7.5.22 | same |
| `code/programs/typescript/journal-app/package-lock.json` | same; `overrides` `tar >=8.0.0` | 8.0.4 | keep override until the app leaves Electron |
| `code/programs/typescript/todo-app/package-lock.json` | same | 8.0.4 | same |

`electron-builder`, `@electron/rebuild`, `node-gyp` and `cacache` call npm
`tar`'s own API from inside their packages. **We cannot substitute this package
there.** Doing so would need an npm `overrides` shim that imitates `x`, `c`,
`t`, `Pack`, `Unpack` and their options, including the lenient behaviour this
design rejects. That is not recommended. The consequence: npm `tar` stays in
those development dependency trees, and must be kept on a patched version, until
each app stops using Electron's build tooling. Those packages do not ship `tar`
in the built app as far as the lockfiles show (every entry is `dev`).

Other archive code in the repository, none of it npm `tar`:

| Where | What | Action |
|---|---|---|
| `code/programs/typescript/unix-tools/src/tar.ts` | our own USTAR tool with direct `node:fs` | **first consumer**: replace its format and extraction code with this package |
| Go, Rust, Python, Ruby, Elixir `unix-tools` | per-language tar tools | unchanged; later lanes |
| `release_gate.py` (VER35c) | bounded Python inspection | unchanged; a separate authority |
| `.github/workflows/*` | system `tar` command | out of scope |

## 10. Non-goals

- **Compression.** `.tar.gz` is a compressor composed with this package. There
  is no TypeScript gzip package today. `@coding-adventures/deflate` uses its own
  wire format, not RFC 1951. `@coding-adventures/zip` exports raw RFC 1951
  inflate and CRC-32 (CMP09), which a gzip package should wrap, but that inflate
  holds the whole output in memory with a 256 MiB ceiling. Streaming `.tar.gz`
  needs a streaming inflate first.
- Updating, appending to or deleting from an existing archive.
- Sparse files, multi-volume archives, ACLs, xattrs, ownership restoration.
- Overwriting, merging into existing trees, `strip-components`, member filters.
  Callers can filter over `parse`.
- A command-line compatible replacement for `tar`.

## 11. Capabilities and package layout

```
code/packages/typescript/tar/           capabilities: []   (pure)
code/packages/typescript/tar-node-fs/   fs create, write, list, read (procfs);
                                        hand-written bridge
```

The core has no runtime dependencies. Each package has `BUILD`, `README.md`,
`CHANGELOG.d/_meta.md` and `required_capabilities.json`, written in literate
style.
