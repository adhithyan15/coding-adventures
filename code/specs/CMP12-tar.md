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

### 1.1 Prerequisites

- **Plain `.tar` needs nothing new.**
- **Streaming `.tar.gz` needs a standard (RFC 1951) streaming inflate. TypeScript
  has none today:** `@coding-adventures/zip`'s inflate is capped and
  non-streaming, and `@coding-adventures/deflate` uses its own wire format.
  gzip support is therefore a **separate, later package** (§10), and is not part
  of this one's first release.
- **Extraction needs Linux with procfs** (§4.2, D5).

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
- *Base-256* (GNU), for `uid`, `gid`, `size` and `mtime` only; in any other
  field a first byte with the high bit set is an error:
  - the first byte is exactly `0x80` (non-negative) or `0xFF` (negative); any
    other value with the high bit set is an error;
  - after `0x80`, the remaining `n-1` bytes are an unsigned big-endian
    magnitude; after `0xFF` the value is that magnitude minus `256^(n-1)`;
  - the whole field is consumed, with no terminator;
  - it is accumulated in `bigint` and converted only after a range check;
  - negative values are allowed for `mtime` only;
  - the writer never emits base-256 (it uses PAX).

Every number must satisfy `|n| <= Number.MAX_SAFE_INTEGER` and its own limit.
`mode` is at most `0o7777777`; only its low 12 bits are meaningful and
reported. `uid` and `gid` range from 0 to `2^53-1`.

**Checksum.** The unsigned sum of the 512 header bytes, with the chksum field
counted as eight spaces. It is verified before any other field is interpreted.
The historical signed-byte sum is not accepted. A checksum catches accidents;
it is not authentication.

### 2.3 Entry types

| typeflag | Meaning | Read | Write |
|---|---|---|---|
| `0`, NUL | regular file | yes (a NUL-typed name ending in `/` is refused) | `0` |
| `5` | directory | yes | yes |
| `2` | symbolic link | yielded; extraction refuses | yes |
| `1` | hard link | yielded; extraction refuses | yes |
| `x` | PAX extended header, next entry | yes | when needed |
| `g` | PAX global header | yes, restricted | never |
| `L`, `K` | GNU long name, long link | yes | never (PAX instead) |
| `3`, `4`, `6` | char device, block device, FIFO | **refused** | never |
| `7`, `S`, `V`, `M`, `D`, others | contiguous, sparse, volume, multivolume, dumpdir, unknown | **refused** | never |

A directory, symlink or hard link must have an **effective** size of 0, that is,
after the precedence of §2.6 has been applied. A file or directory with a
non-empty effective linkname is refused (`bad-header`).

### 2.4 PAX

The payload of an `x` or `g` header is a sequence of records:

```
<length> <key>=<value>\n
```

`<length>` is the decimal byte length of the **whole record**, matching
`[1-9][0-9]*` (no leading zero, sign or space), including its own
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
| `GNU.sparse.*`, `SCHILY.sparse*`, `SCHILY.realsize`, `SUN.holesdata` | **refused** (they change what the data bytes mean) |
| any other key | ignored, but still counted toward `maxMetaBytes`, `maxTotalMetaBytes` and `maxMetaRecords` (§8 D4) |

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
- A `g` header that arrives while an `x`, `L` or `K` is pending is
  `bad-framing`.

### 2.6 Composition and precedence

In the POSIX layout the header's path is `prefix + "/" + name` when `prefix` is
non-empty, else `name`. `name` must be non-empty either way. In the GNU layout
it is `name` alone.

Each field of an entry takes its value from the first of these that has one:

1. the pending `x` record, or `L`/`K` for path and linkpath. Both for one field
   is an error;
2. the global value, for an allow-listed global key (§2.4);
3. the header field.

A later `g` header replaces an earlier one **key by key**; keys it does not
mention keep their value. Path rules (§4.1), limits and type rules apply to the
composed result.

### 2.7 Canonical output

`create` produces exactly one byte sequence for a given list of entries. Golden
fixtures pin it.

- **A PAX record is emitted only when its value does not fit the ustar field.**
  "Fits" means: `path` splits as below; `linkpath` is at most 100 bytes; `uid`
  and `gid` are at most `0o7777777`; `size` and `mtime` are from 0 to
  `0o77777777777`; `uname` and `gname` are at most 31 bytes.
- **Record order** is fixed: `path`, `linkpath`, `size`, `uid`, `gid`, `mtime`,
  `uname`, `gname`. Each `<length>` is the minimal self-consistent decimal.
- **The `x` header** is named `PaxHeaders/<entry index>` (decimal, from 0, not
  counting `x` headers), with mode `0644`, uid, gid and mtime 0, empty owner
  names, and `size` equal to the payload length.
- **A PAX `path` for a directory also ends in `/`.**
- **A ustar field that PAX overrides holds a fixed safe placeholder, never a
  truncation:** `PaxPlaceholder` (with a trailing `/` for a directory) for
  name, with an empty prefix; `PaxPlaceholder` for linkname; zero for numbers;
  empty for `uname` and `gname`.
- **Prefix split.** A directory's name is written with one trailing `/`. If the
  written path is at most 100 bytes it goes in `name` and `prefix` is empty.
  Otherwise split at the rightmost `/` that leaves a `prefix` of 1 to 155 bytes
  and a `name` of 1 to 100 bytes. If there is none, the path does not fit.
- **Numbers** are zero-padded octal followed by one NUL (7 digits in an 8-byte
  field, 11 in a 12-byte field). `devmajor` and `devminor` are zero.
- **Checksum** is six octal digits, NUL, space. **Magic** and version are
  `ustar\0` and `00`.
- **All padding** and unused bytes are zero. The end marker is exactly two zero
  blocks, with no record-size padding after it.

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
  root: ExtractionRoot,                     // branded, single use, §4.2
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

interface ExtractReport {                   // frozen
  readonly entries: number;                 // entries processed
  readonly files: number;                   // files created
  readonly directories: number;             // directories created, implied ones too
  readonly bytes: number;                   // file data bytes written
}

interface ExtractOptions {
  readonly limits?: TarLimits;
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
  payload, the global header map, one input chunk and one output chunk;
- more than 1,024 consecutive empty chunks is `limit-exceeded`;
- **sizes are checked before buffering.** A metadata size is checked against
  `maxMetaBytes` and `maxTotalMetaBytes` before anything is allocated for it; a
  file size against `maxEntryBytes` and `maxTotalBytes` at its header, before
  any data is delivered; and a chunk against `maxArchiveBytes` on arrival,
  before it is copied;
- the end marker and what follows it are validated only if the archive is
  consumed to the end. A caller who stops early has learned nothing about the
  rest. `extractTo` always consumes to the end of the source before it reports
  success.

Inside, the parser is a synchronous push decoder with no I/O: `push(chunk)`
hands it input, `next()` returns **one** event or asks for more input, and
`finish()` declares the end. It never builds a queue of events, and it takes no
new chunk until the last is used up, so a small input holding many empty entries
cannot pile up work (GHSA-9hmx-4f52-v64x). `parse` wraps it. Tests and fuzzing
drive the decoder directly. It is not part of the public surface.

`create` takes `file` entries with a declared `size` and `data` as
`Uint8Array` or `AsyncIterable<Uint8Array>`, and `directory`, `symlink` and
`hardlink` entries. Paths pass the same validation as on read, and the archive
as a whole obeys the tree rules of §4.3 (rules 3, 5 and 6): no duplicate paths,
no collision-key clashes, and nothing beneath a file or a link. It also refuses:

- a mode outside `0` to `0o777`;
- an unpaired surrogate in any string (never replaced by U+FFFD);
- NUL in `uname` or `gname`;
- a number that is not an integer or is out of range for its field (`size`,
  `uid`, `gid` non-negative safe integers; `mtime` a safe integer).

Data chunks are copied before they are used, and no byte past the declared
`size` is ever emitted. A data length that differs from `size` is an error. On
any error `create` stops and **emits no end marker**, so a partial output is
`truncated` to every reader. Defaults make output reproducible: mtime 0,
uid and gid 0, empty owner names, mode `0644` for files and `0755` for
directories. The output is canonical (§2.7). Everything `create` emits, `parse` accepts under the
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
   streams (§8 D3).
5. Does not start with `/` (so no absolute or UNC path).
6. Split on `/`: no empty component, no `.`, no `..`. A directory path may end
   in exactly one `/`; a file or link path, and any link target, may not. A
   *trailing* `/.` is therefore an error too.
7. Each component is within `maxComponentBytes`; the count is within
   `maxDepth`.

One concession for real archives: `tar -C dir .` writes `./` and `./a`
(§8 D2). The rules, in full:

- exactly one leading `./` is removed, once, before the rules above. `././a`
  and `.//a` are refused;
- it applies to entry paths and hard link targets, which are both member names.
  It does not apply to symlink targets;
- the entry `./` itself denotes the root. It must be a directory and appear at
  most once; extraction creates nothing for it;
- a lone `.` is refused in an archive name;
- `TarHeader.path` never ends in `/`. The `./` entry has path `.`. That path is
  produced only for this entry, and `create` accepts it only as a directory. Its
  mode is checked like any other (§4.3 rule 7). `create` strips one leading `./`
  before writing, and writes the `.` entry as `./`.

Nothing else is normalised.

`extractTo` adds rules that depend on the destination, not on the format
(§8 D6). No component may:

- contain any of `<` `>` `"` `|` `?` `*`;
- end in a dot or a space;
- be a Windows device name. The part before the first dot, with trailing spaces
  removed, is compared **case-insensitively** with `CON`, `PRN`, `AUX`, `NUL`,
  `CONIN$`, `CONOUT$`, `COM0`–`COM9`, `LPT0`–`LPT9`, and `COM`/`LPT` followed by
  a superscript `¹`, `²` or `³`.

All path work is iterative. Nothing recurses on attacker-chosen depth.

### 4.2 The filesystem capability

The extractor never sees a path string. It sees directory handles and single
component names.

```ts
/** Authority to add new directories and files inside exactly one directory. */
interface ExtractionDirectory {
  createDirectory(name: string): Promise<void>;                  // fails if present
  openDirectory(name: string): Promise<ExtractionDirectory>;     // never follows a link
  createFile(name: string): Promise<ExtractionFile>;             // exclusive, no follow
  close(): Promise<void>;
}

interface ExtractionFile {
  write(chunk: Uint8Array): Promise<void>;
  setModifiedTime(seconds: number): Promise<void>;
  close(): Promise<void>;
}
```

The interface has **no** link, delete, rename, truncate-existing, read, list,
chown, chmod or parent operation. What is absent cannot be abused. A handle
names a directory object, not a path prefix, and cannot be turned back into its
parent.

**The root handle is a different type.** `extractTo` accepts only a branded
`ExtractionRoot`, verified at run time, not only by the type checker (VER00
§8.6.4). Handles returned by `openDirectory` never carry the brand, so a child
cannot be passed as a root. `extractTo` claims the root **synchronously, before
its first await**, so two calls cannot share it; a second claim fails with
`root-not-empty`. The brand guards against mistakes by the consumer. It is not a
defense against a hostile provider, which is trusted code. The core exports a
factory that providers use to build an `ExtractionRoot`. The brand and the
one-shot claim are private fields of that object. There is no module-level
registry.

**The root is empty by construction.** There is no listing operation, so a root
is minted only by creating a new directory. The provider has no way to wrap an
existing one.

#### Minting the root

Minting is a **separate capability** from extraction (§8 D11):

```ts
/** Authority to create one directory, with one fixed name, once. */
interface ExtractionRootGrant {
  mint(): Promise<ExtractionRoot>;
}
```

It may create exactly one new directory, with one given name, inside a parent
handle the consumer supplies, and perform the open and `fstat` calls that
checking it needs. It can do nothing else. The consumer attenuates its own wider
authority to this single-name grant before passing it in (CLAUDE.md rule 18).
The name must be a single valid component. The parent is supplied as an
already-open directory descriptor wrapped in an adapter type, never as a path
string. `mint` calls `fstat` on that descriptor and addresses the new name
through it.

The Linux adapter mints in this order and refuses at the first failure:

1. The parent must be a directory writable only by the current user or root:
   owned by the effective uid or by root, with no group or other write bit. A
   shared directory such as `/tmp` is refused, sticky or not.
2. Create the root with `mkdir`, mode `0700`. "Already exists" is fatal.
3. Open it with `O_DIRECTORY | O_NOFOLLOW`.
4. Refuse unless `fstat` of that descriptor shows a directory, owned by the
   effective uid, with no group or other write permission.

The effective uid is a value injected at the application boundary; the adapter
does not ask the process for it. The root keeps mode `0700`: widening it when
publishing the result is the consumer's act, with the consumer's authority.

**Attacker model.** In scope: the author of the archive, and local processes
running as other, non-root users. **Out of scope: other processes running as the
same uid, or as root.** Such a process can rename, replace or delete the root or
anything under it; create files and links inside it during extraction, including
a directory between `mkdir` and open; rewrite what was extracted before the
consumer reads it; and reach the extractor's own descriptors or memory through
`/proc` or a debugger. No check here prevents that. The exclusive and no-follow
operations still make many such changes fail loudly, which is not a guarantee.

The in-memory implementation mints the same way, by creating a new directory.

#### Handle rules

- A closed handle rejects every operation **without touching its descriptor
  number**, which the operating system may already have reused. `close` waits
  for operations in flight before it releases the descriptor.
- Descriptors are private. Handles cannot be serialised.
- Each entry is walked from the root handle, one `openDirectory` per component.
  No path is re-resolved as a string. At most `maxDepth` directory handles are
  open besides the root.
- When the adapter first opens a directory it created, it records the
  directory's `(dev, ino)`. A later open of the same name that shows a different
  pair is refused. The `(dev, ino)` values are compared as `bigint`.
- On **every** exit, success or failure, `extractTo` closes every handle it
  holds, the root included, and calls `return()` on the source iterator.
- An empty name is rejected.

Implementations **must** reject any name that is empty, contains `/`, `\` or NUL,
or equals `.` or `..`, even though the core never sends one, and must perform each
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
rather than fall back to path strings (§8 D5). This relies on a trusted host and
procfs. Any failure on the procfs route is fatal; there is no fallback.

The walk's directory opens and the identity `fstat` calls are declared in the
per-root grant (§8 D11). `/proc/self/fd` lies **outside the path scope any grant
declares**. It is recorded as an **analyzer gap** (§11) and does not count as a
clean pass.

### 4.3 Extraction policy

`extractTo` processes one entry at a time, fully awaited. There is no
concurrency, no job count, no path reservation table and no directory cache that
grants permission.

1. The root is new and empty (§4.2), so nothing that existed before can be
   overwritten or followed (§8 D1).
2. It keeps an in-memory tree of what **it** created. The tree can only cause a
   refusal; it never replaces a check by the capability.
3. A parent that the tree records as a file or link is refused. Missing parents
   are created, and every parent is opened from the root, one component at a
   time (§4.2).
4. Every file and directory is created exclusively. "Already exists" is fatal.
5. A repeated path is refused. The one exception is an explicit directory entry
   for a directory already implied by an earlier path (same spelling), once.
6. **Collision key.** For each component: NFKD; drop default-ignorable code
   points; lower-case; upper-case; lower-case; NFKD (all locale-independent).
   Lower-casing first matters: `ẞ` (U+1E9E) has no upper-case change, so
   upper-casing first would leave it as `ß` and miss `ss`. Two different
   spellings with one key among siblings are refused, so `ẞ`/`ß`/`ss`,
   `ﬀ`/`ff`, `é` composed/decomposed and `A`/`a` collide. A test checks that
   `key(key(c)) == key(c)` for every code point; if a Unicode version breaks
   that, the key is iterated to a fixed point. Filesystem folding tables differ
   from any fixed key, so this is the early refusal and **rule 4 is the
   backstop**: the filesystem itself reports what the key missed.
7. `setuid`, `setgid` and sticky bits refuse the entry (`privileged-mode`). No
   option applies them. Devices and FIFOs never reach extraction (§2.3).
8. **No archive mode bit is applied**, including the executable bit: files are
   `0666` and directories `0777` less the process umask, as an ordinary create.
   Owner, group, ACLs and xattrs are never applied. mtime is applied to files
   only if `mtime: "apply"`, and must then be from 0 to 8,640,000,000,000
   seconds; a value outside that fails (`bad-number`) **before the file is
   created**. A negative time is never passed to the host.
9. **Links are refused.** Any symlink or hard link entry fails with
   `link-refused` (§8 D7). No option changes this in v1.

**Failure.** The first violation stops extraction and throws. Partial output
remains, because the capability cannot delete. Callers extract into a fresh
staging directory and publish it only on success.

#### Future work: contained links (not in v1)

A later `links: "contained"` option is a new decision and needs its own threat
model, tests and capability review. Notes for it:

- A symlink target would pass §4.1 (relative, no `..`, no `.`), and symlinks
  would be created only after every file and directory, so that nothing is
  written through one.
- A hard link target would have to be a regular file this extraction already
  created, checked by identity; never a directory, a link, a forward or a self
  reference.
- *Containment argument.* With an empty root every link is ours, and a target
  with no `..` names only something below the directory holding the link, so any
  chain moves downward inside the root. `..` cannot be checked lexically:
  `s1 -> .` then `s2 -> s1/../x` passes such a check and escapes on disk.
- `..` targets, as in `node_modules/.bin`, would still be refused.
- It widens the adapter's authority (link creation).

### 4.4 Threat model

Each row needs a test named with its CWE. "Twin" means a benign archive that
differs only in the hostile detail and must be accepted.

| Id | CWE | Attack | Defense | Required test |
|---|---|---|---|---|
| T1 | 22 | `../x`, `a/../../x`, `/etc/x`, `//host/share`, `C:\x`, `C:x`, `a\..\x`, trailing `/.` | §4.1 | each form via name, prefix, `L`, PAX `path`, and linkPath; twin |
| T2 | 158 | NUL in a ustar, GNU or PAX name | §2.2, §2.4, §4.1: error, never truncation | all three encodings |
| T3 | 59, 61 | symlink or hard link pointing outside | every link refused (§4.3 rule 9) | absolute, `..`, drive, backslash and harmless targets all refused |
| T4 | 59 | a link, then a file written through it | the link is refused before anything follows it | `d -> x` then `d/f`; hard link then same name again |
| T5 | 59 | link chains (`s1 -> .`, `s2 -> s1/..`) | no link is ever created; the capability has no link operation | property test over random link graphs: each is refused and the fake filesystem holds no link |
| T6 | 367 | a directory swapped for a link during extraction | handle-relative, no-follow, exclusive operations; no authority cache; sequential | fake filesystem that mutates between any two calls; Linux adapter race test |
| T7 | 409 | decompression bomb | core does not decompress; `maxArchiveBytes` counts every byte fed to the decoder and stops the source | endless zero source; endless entry source |
| T8 | 400, 770 | many entries, huge files, long names, huge or many PAX headers, deep paths | §5, checked before allocation | one test at each limit and one past it |
| T9 | 190 | octal or base-256 overflow; negative size | §2.2 | boundary values around `2^53`, `0xFF` size |
| T10 | 20 | bad or signed-only checksum, unknown magic | verified first | every header byte flipped |
| T11 | 436 | parser differential / file smuggling | §2.5 | PAX size before `x`, `g`, `L`, `K`; newline inside a value; data after end marker |
| T12 | 93 | newline injection forges a PAX record | length-delimited records | value containing `\n30 path=...` |
| T13 | 176 | Unicode names that the filesystem merges | §4.3 rules 6 and 4 | `ẞ`/`ß`/`ss`, ligature, NFC/NFD, ignorable; idempotence over every code point |
| T14 | 178 | case-insensitive collision, including between implied parents | same | `A/x` then `a/y`; `File`/`file` |
| T15 | 732, 250 | devices, FIFOs, setuid, ownership | §2.3, §4.3 rules 7 and 8 | each type and bit; assert created files are not executable; the interface has no chmod or chown |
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
  It **runs in CI** with:

  | Setting | Value |
  |---|---|
  | seed | fixed and recorded |
  | iterations, per target | at least 100,000 |
  | input size | at most 64 KiB |
  | limits | lowered: 1 MiB archive, 1 MiB total, 256 entries, depth 8, 4 KiB metadata |
  | time per case | 1 s, from a clock the entry file injects |
  | heap | 256 MiB ceiling |
  | filesystem | in-memory, with its own bounds on nodes and bytes |

  A crash, a timeout or a breach of any ceiling **fails the run**, and the input
  is committed as a fixture. Each fuzz target also has a CI wall-clock timeout.
  The current seed and case index are logged before each case, so a hang can be
  replayed. The 256 MiB ceiling counts `heapUsed` plus `arrayBuffers`.
- **Parser fixtures for NUL handling:** NUL followed by `\n`, `\r`, U+2028 and
  U+2029, in each of ustar fields, `L`/`K` payloads and PAX values.
- **The fake filesystem** is an `ExtractionDirectory` that models inodes, symlink
  resolution as a kernel does it (for links an adversary plants during a test),
  and optional case or normalisation folding. It can inject a failure or a concurrent change before
  any call. It is passed in as an argument. No spies, no monkey patching
  ([CI-S16](CI-S16-no-monkey-patching.md)).
- **Negative controls.** **Every CWE class in §4.4 has one, injected**: the
  class's oracle is run against a deliberately unsafe stand-in or a known-bad
  sequence, passed in as an argument, and must report the failure. Production
  code gains no switch that turns a defense off. For example, the escape oracle
  must report an escape when a test drives the fake directly with a known-bad
  sequence, and a collision when the folding fake is given two merged names.
  Every hostile fixture also has its twin, so a parser that rejects everything
  fails.
- **Advisory fixtures** (§7) are produced by **our own generator** from the
  described weakness. They are never copied from a proof of concept or from npm
  `tar`. A test asserts that the set of advisory fixture names **equals** the set
  of GHSA ids in §7.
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
| GHSA-j44m-qm6p-hp7m | overwrite through link | links refused; §4.3 rules 1, 4 |
| GHSA-r628-mhmh-qjhw | directory cache poisoning | no authority cache; no replace or delete |
| GHSA-9r2w-394v-53qc | cache poisoning via symlinks | same; links refused |
| GHSA-qq89-hq3f-393p | cache poisoning via symlinks | same; collision key |
| GHSA-r6q2-hw4h-h46w | ligature collision race, APFS | §4.3 rule 6; sequential |
| GHSA-34x7-hfp2-rc4v | hard link traversal | links refused |
| GHSA-83g3-92jg-28cx | hard link escape via symlink chain | links refused |
| GHSA-qffp-2rhf-9h96 | drive-relative hard link | §4.1.4 |
| GHSA-9ppj-qmqm-q256 | drive-relative symlink | §4.1.4 |
| GHSA-mhqm-9wj8-w7r4 | nested symlink plus `..` | links refused |
| GHSA-jmj2-9c5q-vw73 | entry path ending `/.` | §4.1.6 |
| GHSA-hqgx-p3r3-2cfg | backslash differential | §4.1.3 |
| GHSA-gvrf-jx37-rjv5 | lexical `..` after symlink | links refused |
| GHSA-6wwr-g865-f46r | nested symlink target | links refused |
| GHSA-4pf9-5fpx-xmr6 | in-archive symlink chain | links refused |
| GHSA-3wwj-8j6r-q339 | chained symlinks | links refused |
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
| GHSA-98v3-7xjr-fg83 | deadlock on self-related linkpath | no locks; links refused |
| GHSA-72fp-85cc-g945 | crash on zstd magic | no compression detection |

## 8. Decisions

Decided by the coordinator on 2026-12-26. Changing one needs a new decision, not
an implementation choice.

| # | Decision | Rationale | Reverse if |
|---|---|---|---|
| D1 | Extraction targets an empty directory only. | No existing file or link can be overwritten or followed; containment does not depend on inspecting prior contents. | A named consumer must merge into an existing tree and brings a reviewed overwrite and link policy. |
| D2 | One leading `./` is accepted and removed; nothing else is normalised. | `tar -C dir .` output is otherwise unreadable. | The removal is shown to create a parser differential, or producers in use need no `./`. |
| D3 | Every colon in a name is refused. | Covers drive letters, drive-relative names and NTFS streams with one rule. | A real archive a consumer must read has POSIX names with colons. |
| D4 | Unknown PAX keys are ignored, but still count toward the PAX header size and record limits. Sparse keys (§2.4) stay refused. | Common writers add xattr and vendor keys; none are applied; limits stop them being used to exhaust memory. | An ignored key is found to change framing or names in another reader, or a consumer needs strict refusal (VER35c does). |
| D5 | macOS and Windows extraction is refused. | `node:fs` offers no handle-relative operations there, and path strings reopen TOCTOU. | A handle-relative native binding exists and passes the same race tests. |
| D6 | Windows-reserved names are refused on extract on every platform. | One behaviour everywhere; output stays portable. | A consumer must extract such a name (for example `aux.c`) on Linux. |
| D7 | Links are refused in v1. `links: "contained"` is future work with its own threat notes (§4.3). | Link handling is where most npm `tar` escapes were; no consumer needs it. | A consumer needs links. That is a new decision, with its own review. |
| D8 | GNU long names are read only; the writer uses PAX. | One write format; matches #22979. | A consumer's reader handles GNU long names but not PAX. |
| D9 | A repeated path is refused; there is no "last one wins". | Replacement needs delete or truncate authority and helps smuggling. | A consumer must read appended (`tar -r`) archives. |
| D10 | `parse` rejects unsafe names rather than reporting them. | No consumer of `parse` can join a hostile path by accident. | A consumer needs to inspect hostile archives; then as a separate, clearly unsafe surface. |
| D11 | The native adapter declares **two grants**. (a) **Minting:** create exactly one new directory with one given name inside a consumer-supplied parent handle, plus the open and `fstat` calls minting needs. (b) **Per root**, inside that root only: mkdir and exclusive create-file, with writing to the files so created (`fs` `create` and `write`); and open-directory (`O_DIRECTORY\|O_NOFOLLOW`) and `fstat` on directories, for the walk and the `(dev, ino)` check. Setting the modification time of a file this grant created, through its own descriptor, is part of write. It grants no other metadata change. It excludes reading file contents, listing directories, deleting, renaming, chmod and chown. The consumer attenuates its own wider authority to each before passing it in (rule 18). `/proc/self/fd` is an analyzer gap outside the declared path scope, not a clean pass. | Smallest authority that can extract into a directory known to be new. | A consumer needs mode bits or links, or the analyzer or platform shows another operation is unavoidable. Either is a new decision. |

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

**The npm `tar` copies inside node-gyp and the Electron builders stay, kept on patched versions, until each app leaves Electron (UI93; tracked in #22979).**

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
code/packages/typescript/tar-node-fs/   (a) mint: create one named directory in
                                            a supplied parent; open, fstat
                                        (b) per root: mkdir, exclusive create-file
                                            and write; open-directory and fstat
                                            on directories
                                        hand-written bridge
```

Gaps to record in the adapter's README, not to paper over. An unresolved gap is
**not a clean pass**:

- the manifest schema expresses an `fs` target as a path or glob, not as a
  runtime handle or a single-name grant. The bridge is hand-written, to be
  generated from Warrant capability contracts;
- `/proc/self/fd` is outside the declared path scope.

Grant (b) excludes reading file contents, listing directories, deleting,
renaming, chmod and chown. The schema has no separate action for opening a
directory or for `fstat`; if the bridge has to spell them `fs` `read`, that
entry covers only those two operations on directories and nothing more.

This limit is not enforced by the manifest and is recorded as a gap. A test with
an injected fake checks that the adapter never reads file contents or lists a
directory.

The core has no runtime dependencies. Each package has `BUILD`, `README.md`,
`CHANGELOG.d/_meta.md` and `required_capabilities.json`, written in literate
style.
