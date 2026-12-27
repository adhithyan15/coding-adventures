# safex-std

**SafeX's built-ins**: the formats people otherwise write by hand, each one
written once in [SafeX](../safex-lang/README.md) from the standard that defines
it. Milestone M6 of the SafeX plan.

## Where it sits

```text
safex-std           this crate: SafeX modules as text, a loader, lock pins
  `-- safex-lang    source -> checked pattern, explain
        `-- safex-vm  pattern IR, checks, matching
```

A built-in is an ordinary module in `modules/`. There is no matcher written in
Rust behind it: what `explain` reports about it is what runs.

## Use

```rust
use safex_lang::{compile_with, Modules, Options, Parameters};
use safex_std::StdLoader;

let source = "\
use ipv4_address from \"safex-std/ipv4\"

pattern peer:
    whole text
    capture address: ipv4_address
";
let library = StdLoader::new();
let pattern = compile_with(
    source,
    None,
    &Parameters::new(),
    &Options::default(),
    &Modules::from_loader(&library),
)
.unwrap();
assert!(pattern.is_match("192.0.2.1").unwrap());
```

`BuiltIn::named("ipv4_address")` gives the same as a ready `whole text`
pattern, pinned. `StdLoader::with_fallback` adds your own modules.
`lock()` pins every built-in module by SHA-256.

## Tier 1: sets and set operations

SAFEX20 §4.4's named sets, `or` and `except` are part of the language, and a
module cannot export a set, so this crate adds no SafeX for them.
`tests/sets.rs` checks them over every Unicode scalar value. SafeX v1 has no
intersection of sets.

## Built-ins

Each is validated by hand-checked vectors, a differential against a
recognizer written in Rust from the same standard (random text and near
misses), `explain`, a work-against-length test and a fuzz target.

### `ipv4_address` (`safex-std/ipv4`)

Dotted decimal: exactly four octets, each 0 to 255, with no leading zero.
RFC 3986 §3.2.2 <https://www.rfc-editor.org/rfc/rfc3986#section-3.2.2>.
It does not accept the other spellings `inet_aton` takes (`127.1`,
`0x7f.0.0.1`, octal), which is why they are not valid here.

### `uuid`, `versioned_uuid` (`safex-std/uuid`)

`8-4-4-4-12` hexadecimal digits, RFC 9562 §4
<https://www.rfc-editor.org/rfc/rfc9562#section-4>. Either case, as the ABNF
says; nothing is normalized, so compare values, not texts. No braces, `urn:`
prefix or unhyphenated form. `uuid` takes any value, Nil and Max included;
`versioned_uuid` wants the RFC's variant and a version from 1 to 8.

### `hex_colour` (`safex-std/colour`)

`#` then 3, 4, 6 or 8 hexadecimal digits, CSS Color 4 §5.2
<https://www.w3.org/TR/css-color-4/#hex-notation>. Either case. Not named
colours or `rgb()`.

### `email_address`, `dot_atom_email_address` (`safex-std/email`)

The grammar `<input type=email>` uses: WHATWG HTML, "valid email address"
<https://html.spec.whatwg.org/multipage/input.html#valid-e-mail-address>.
Domain labels are at most 63 characters, as a limit in the pattern. ASCII
only; no quoted local parts, comments or address literals; no limit on the
local part or the whole address.

**`email_address` accepts `.a@b`, `a.@b` and `a..b@c`**, because that grammar
does. `dot_atom_email_address` refuses them (RFC 5322 §3.2.3 `dot-atom-text`
for the local part). Both refuse a dot at either end of the domain, or two
together.

### `full_date`, `full_time`, `date_time` (`safex-std/rfc3339`)

RFC 3339 §5.6 and §5.7
<https://www.rfc-editor.org/rfc/rfc3339#section-5.6>.

- **The calendar is checked**, leap years included, as a finite table in the
  pattern (two look-backs of at most ten characters).
- **Leap seconds are not**: `:60` is accepted in any minute. Which instants had
  one is a table that changes by announcement.
- `T` and `Z` in either case; a space instead of `T` is refused.
- Offsets to `±23:59`; `-00:00` is accepted. A fraction has no length limit.

Captures: `year`, `month`, `day`; `hour`, `minute`, `second`, `offset`; under
`date` and `time` in `date_time`.

### `semantic_version` (`safex-std/semver`)

SemVer 2.0.0 by its grammar <https://semver.org/spec/v2.0.0.html>: no `v`
prefix, no leading zeros in numbers. No size limit, so a number may not fit any
integer type. Captures `major`, `minor`, `patch`, and `prerelease` and `build`
when present.

### `unsigned_integer`, `integer`, `decimal_number`, `json_number` (`safex-std/number`)

The JSON number grammar, RFC 8259 §6
<https://www.rfc-editor.org/rfc/rfc8259#section-6>, and its parts:
`0|[1-9]…`; with an optional `-`; with a required fraction; the whole grammar.
No `+`, leading zeros, `.5`, `1.`, `NaN`, separators or other bases, and no
range limit.

### `host_name` (`safex-std/hostname`)

RFC 1123 §2.1 <https://www.rfc-editor.org/rfc/rfc1123#section-2.1>: labels of
ASCII letters, digits and inner hyphens, **each at most 63**, the whole name
**at most 253** (RFC 1035 §2.3.4). Both limits are in the pattern; the second
is a look-ahead from the start of the name. No trailing dot, `_` or non-ASCII.

**An IP address is not a host name.** RFC 1123 §2.1 says "a valid host name
can never have the dotted-decimal form #.#.#.#", since the last label is
alphabetic. So the last label must **start with a letter**, as in `http_url`.
`127.0.0.1`, `999`, `2130706433`, `010.010.010.010`, `0x7f.0.0.1` and
`0x7f000001` are all refused; a WHATWG URL parser reads several of them as an
address. A search can still find a name *inside* such a text (`x7f` in
`0x7f.0.0.1`), so validate with `whole text`.

The look-ahead makes the cost factor large: over long runs of name characters
a search costs about 1,274 metered steps a byte. There are two default budgets.
`find` and `is_match` get 100,000,000 steps (`max_match_steps`) and complete up
to about 78,000 bytes of such text; `find_all`, `split` and `replace` get
200,000,000 (`max_iteration_steps`) and complete up to about 157,000 bytes
(about 153 KiB). Both depend a little on the text, and beyond them the call
ends in a typed budget error. `explain` bounds the search at
`326136 x (N + 1)` for N characters (a whole-text pattern at
`326138 x (N + 1)`). Text with breaks in it is far cheaper (about 30 steps a
byte for `example.com ` repeated). Validating a whole text looks ahead once.

`date_time` in a search also passes the `find` budget before 1 MiB, on a
fraction of about 800,000 digits. SAFEX22 §6 has the measured cost and the
`explain` bound of every built-in; size budgets from the bound.

### `http_url` (`safex-std/url`)

A **subset** of the WHATWG URL Standard's writing grammar
<https://url.spec.whatwg.org/#url-writing>: absolute `http` and `https` URLs
with an IPv4 or ASCII-domain host, an optional port to 65535, path, query and
fragment. Left out: other schemes, relative URLs, IPv6, internationalized and
`xn--` domains, a domain whose last label starts with a digit, a trailing dot,
credentials.

In the domain: **every label with `--` as its third and fourth characters is
refused** (the URL Standard's CheckHyphens rule), not only `xn--` labels, so
`ab--c.com` is refused; a label is at most **63** characters and the domain at
most **253**; `_` is refused. A browser's parser accepts much more than this; and an accepted
URL can still point at a private host (CWE-918 is **not** addressed).

Captures `scheme`, `host`, `port`, `path`, `query`, `fragment`.

`explain` reports no issue. `safex-lang` looks for *harmless* splits in the
domain labels with their look-ahead set aside, which can only find more splits,
and finds none.

### `mime_type` (`safex-std/mime`)

The WHATWG "valid MIME type string"
<https://mimesniff.spec.whatwg.org/#valid-mime-type>: HTTP's `media-type`
(RFC 9110 §8.3.1) with parameters and quoted strings. Captures `type`,
`subtype` and `parameters` (as one text: a capture cannot repeat). Duplicate
parameter names and IANA registration are not checked.

### Capture-free variants: `NAME_text`

`email_address_text`, `dot_atom_email_address_text`, `full_date_text`,
`full_time_text`, `date_time_text`, `semantic_version_text`, `http_url_text`
and `mime_type_text`, each in the module of the built-in it is named after. A
built-in that captures cannot be repeated (`SFX-CAP-002`); its `_text` variant
can, and recognises **exactly the same texts**:

```rust
use safex_lang::{compile_with, Modules, Options, Parameters};
use safex_std::StdLoader;

let source = "\
use semantic_version_text from \"safex-std/semver\"

pattern versions:
    whole text
    semantic_version_text, repeated, separated by \", \"
";
let library = StdLoader::new();
let pattern = compile_with(
    source,
    None,
    &Parameters::new(),
    &Options::default(),
    &Modules::from_loader(&library),
)
.unwrap();
assert!(pattern.is_match("1.0.0, 2.0.0-rc.1").unwrap());
```

### Splitting an accepted list: check the separator first

To read the parts you split the text at the separator and give each piece to
the capturing built-in. **That is safe only if no item can hold the separator,
and the compiler refuses a list whose separator an item can hold**
(`SFX-AMBIG-004`, or `SFX-LIM-007` if it cannot finish the check).

`mime_type_text separated by ", "` is refused: `text/plain;x=", text/html,
a/b;y="` is **one** type, and splitting it would hand you `text/html`, which
nobody wrote.

**Not working today:** the email, host name and URL built-ins are refused by
the current compiler for their domain labels, and a list of URLs at a safe
separator does not finish the check. See SAFEX22 §5.1.

| Variant | Safe to split on | **Not** safe (examples) |
|---|---|---|
| `email_address_text`, `dot_atom_email_address_text` | `,` `;` space, tab, LF or CR | `\|` `/` `.` `-` `@` |
| `full_date_text` | `,` `;` space, tab, LF or CR, `\|` `/` `:` | `-` |
| `full_time_text` | `,` `;` space, tab, LF or CR, `\|` `/` | `:` `.` `+` `-` |
| `date_time_text` | `,` `;` space, tab, LF or CR, `\|` `/` | `:` `.` `+` `-` `T` |
| `semantic_version_text` | `,` `;` space, tab, LF or CR, `\|` `/` `:` | `.` `-` `+` |
| `http_url_text` | space, tab, LF or CR, `\|` | `,` `;` `.` `-` `:` `/` |
| `mime_type_text` | **LF or CR only** | `,` `;` space, tab, `\|` `.` `-` `:` `/` |

A sufficient rule, for any separator: it is safe if it holds, exactly once, a
character no item can hold (so `, ` is safe between URLs). SAFEX22 §5.1 gives
each variant's full alphabet; `tests/separators.rs` checks it over every
Unicode scalar value.

Split at that string, not with "split lines" or "split on white space": URLs
can hold U+2028 and U+00A0, and quoted MIME values U+0085 and U+00A0.
HTTP-style comma lists of MIME types need a real parser.

## Read this before using one

- A built-in decides the **form** of a text, not whether the thing exists.
- A snippet has no scope. In a search it finds the form wherever it starts,
  including inside a longer run: a search for an IPv4 address finds
  `56.1.1.1` inside `256.1.1.1`. To validate a value, use `whole text`.
- **The 253-character limit of `host_name` (and of the domain in `http_url`)
  counts name characters after the name too.** It is a look-ahead over ASCII
  letters, digits, `-` and `.`: in a whole-text pattern `host_name ".z"`, the
  name may be at most 251 characters.
- **Inside `before` or `after`** only `ipv4_address`, `uuid`,
  `versioned_uuid` and `hex_colour` are accepted. Every capturing built-in is
  refused, as are those that look ahead or behind (`mime_type_text` and
  `date_time_text` among them) and those of unbounded length (SAFEX22 §5).
- **A built-in with captures cannot be repeated** (`SFX-CAP-002`): the email,
  date and time, version, URL and MIME built-ins. Use the `_text` variant for
  a list. The others repeat.

## Evidence

Tested, not proved. Labels are those of SAFEX21 §12: `modelled` means tests
exercise the claim and nothing has proved it; `not-live` means it has not
been shown. Nothing here is proved.

| Built-in | CWE | Claim | Tests | Status |
|---|---|---|---|---|
| Tier 1 sets | 20, 185 | The named sets and operators mean what SAFEX20 §4.4 says (not the Unicode categories, which `safex-lang` tests) | `tests/sets.rs`, every scalar value | Modelled |
| `ipv4_address` | 20, 185, 186, 1389 | Accepts exactly RFC 3986 `IPv4address`, so no leading zero is read as octal elsewhere | Vectors; all 2,441,406 strings to 9 characters over `0125.`; every octet spelling to 4 digits in each place; two oracles (hand-written and `std::net::Ipv4Addr`) on random and near-miss text | Modelled |
| `ipv4_address` | 1333, 400 | Work is linear in the input | Metered steps to 512 KiB, validation and search; `explain` finds no issue | Modelled |
| `uuid`, `versioned_uuid` | 20, 185, 186 | Accepts exactly the form; the versioned one checks version and variant | RFC 9562 appendix A vectors; every byte-valued character in each of 36 places; random and near-miss differential with controls | Modelled |
| `uuid`, `versioned_uuid` | 1333, 400 | Work is linear in the input | Metered steps to 512 KiB; `explain` finds no issue | Modelled |
| `hex_colour` | 20, 185, 186, 1333 | Accepts exactly the four forms; linear | Vectors; all strings to 10 characters over `#a1g`; differential with a control; metered steps; `explain` | Modelled |
| `email_address`, `dot_atom_email_address` | 20, 185, 186 | Accepts exactly the stated grammar, including its loose local part | Vectors; all strings to 9 characters over `a.-@`; label lengths 1 to 130; differential with controls | Modelled |
| `email_address`, `dot_atom_email_address` | 1333, 400 | Work is linear in the input | Metered steps to 512 KiB; `explain` finds no issue | Modelled |
| `full_date` | 20, 185, 1286 | Only dates on the proleptic Gregorian calendar, years 0000 to 9999 | Every month end of every year (2,425 leap days accepted), against arithmetic | Modelled |
| `full_time`, `date_time` | 20, 185, 186 | RFC 3339 fields and offsets; leap seconds not checked | §5.8 examples; every two-digit value of each clock field; differential with a control | Modelled |
| the three | 1333, 400 | Work is linear in the input | Metered steps to 512 KiB; `explain` finds no issue | Modelled |
| `semantic_version` | 20, 185, 186 | Accepts exactly the SemVer 2.0.0 grammar | The specification's examples; all strings to 8 characters over `01a.-+`; differential with a control | Modelled |
| `semantic_version` | 1333, 400 | Work is linear in the input | Metered steps to 512 KiB, long failing identifiers included; `explain` finds no issue | Modelled |
| the four number forms | 20, 185, 186 | Accepts exactly the parts of the RFC 8259 grammar | Vectors; all strings to 7 characters over `01-+.e`; differential with controls; accepted texts parse as `f64` (one way) | Modelled |
| the four number forms | 1333, 400 | Work is linear in the input | Metered steps to 512 KiB; `explain` finds no issue | Modelled |
| the four number forms | 190, 197 | **Not addressed**: the size of a number is unbounded | none | `not-live` |
| `host_name` | 20, 185, 1286, 918 | RFC 1123 labels, both length limits, and no IP-address form is a name (not a claim about where a name resolves) | Label lengths 1 to 130; name lengths 1 to 600; address forms as negative vectors; all strings to 9 characters over `a1-._` and over `07xf.`; differential with two controls | Modelled |
| `host_name` | 1333, 400 | Work is linear in the input, about 1,274 steps a byte in a search of a long run | Metered steps, the per-byte figure pinned; budget errors are typed; `explain` finds no issue | Modelled |
| `http_url` | 20, 185, 186 | Every accepted text has the form of the stated subset | Vectors; every port to 99,999; every scalar value in a path and a query; differential with a control | Modelled |
| `http_url` | 1333, 400 | Work is linear in the input, with a large factor in a search | Metered steps; budget errors are typed | Modelled |
| `http_url` | 601, 918 | **Not addressed**: a well-formed URL may lead anywhere | none | `not-live` |
| `mime_type` | 20, 185, 186 | Accepts exactly RFC 9110 `media-type` over characters: quoted strings accept U+0080 to U+00FF (`obs-text`), C1 controls included, and nothing above | Vectors; all strings to 8 characters over `a/;= "`; differential with a control | Modelled |
| `mime_type` | 1333, 400 | Work is linear in the input | Metered steps to 512 KiB, long blank and quoted runs included; `explain` finds no issue | Modelled |
| the eight `_text` variants | 185 | Each recognises exactly the language of the built-in it is named after | `tests/capture_free.rs`: equal lowered trees once capture nodes are removed; differential against that built-in and its oracle; exhaustive sweeps; vectors | Modelled |
| the eight `_text` variants | 1333, 400 | Work is linear in the input | Metered steps to 512 KiB; `explain`, as for the built-in | Modelled |
| The separator table | 436, 20 | A safe separator splits an accepted list into its items; the listed unsafe ones do not | `tests/separators.rs`: every scalar value, round trips, counterexamples | Modelled |
| Cost per byte | 400, 1333 | The SAFEX22 §6 figures: worst shapes found, not bounds | `tests/costs.rs` | Modelled |
| The loader | 22, 829 | A `safex-std/` name is never passed to another loader | `tests/loader.rs` | Modelled |
| The built-ins together | 185 | Composing them does not weaken a check: seams are judged, the lock refuses altered text | `tests/compose.rs` | Modelled |
| The fuzz targets | 20, 185 | No panic, difference from the oracle or budget error on mutated inputs | Short campaigns in `BUILD`, with a sabotage control; byte mutation and no code coverage, so weak | Modelled |
| The crate | 22 | No host I/O | `required_capabilities.json` declares none; no capability audit has run | `not-live` |

## Testing

```sh
sh BUILD
# The long fuzz campaigns (30 seconds a target unless set):
SAFEX_FUZZ_SECONDS=600 cargo test --release -p safex-std --test fuzz_targets \
    long_ -- --ignored --nocapture
```

See [standalone qualification](QUALIFICATION.md) for the preserved source/pins,
complete checks, capability-analysis coverage and verified parent incorporation.
