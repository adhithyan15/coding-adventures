# SAFEX22: SafeX's standard built-ins

## 0. Status and scope

**Status: implemented** by `rust/safex-std` (milestone M6). Unlike
[SAFEX20](SAFEX20-readable-pattern-language.md) and
[SAFEX23](SAFEX23-snippets-and-modules.md), this document was written
**after** the implementation, against the repository's spec-first rule. It
describes what the code does. From here on, a change to a built-in's language
changes this document first.

It extends:
- [SAFEX20](SAFEX20-readable-pattern-language.md), the readable SafeX
  language;
- [SAFEX21](SAFEX21-pattern-vm.md), the pattern IR, the VM and its budgets;
- [SAFEX23](SAFEX23-snippets-and-modules.md), snippets and modules.

It relaxes nothing in [SAFEX00](SAFEX00-checked-pattern-language.md). Nothing
here is proved. §9 gives the evidence status of each claim.

**Purpose.** People keep rewriting the same few patterns: an address, a date,
a version, a URL. They get them wrong often enough to matter, and the mistake
is usually a security one: a validator that accepts more than its author
believes. Each built-in is written **once**, in SafeX, from the standard that
defines the format, with its accepted language stated exactly.

SAFEX20 §0 expects the library to be chosen from published corpora of
real-world regexes. **That has not been done.** This first set was chosen by
judgement. Choosing further built-ins from a corpus remains open.

## 1. Commitments

- **SFX-S1: a built-in is only SafeX.** It is module text holding `snippet`s.
  No matcher written in the host language stands behind one, and the core has
  no special case for any. What `explain` says about a built-in is what runs.
- **SFX-S2: the accepted language is stated.** Each built-in names its
  normative source and, where it takes less than that source allows, says what
  it leaves out. Where it takes less, it is a **subset**: it never accepts
  text the stated source refuses, **except where §4 lists it under Not
  checked**. §4.6 is the case today: a second of `60` is accepted in any
  minute, although RFC 3339 §5.7 allows it only at a real leap second.
- **SFX-S3: form, not existence.** A built-in decides whether text has a
  form. It does not say that an address is reachable, a mailbox exists, a name
  resolves or a URL is safe to fetch.
- **SFX-S4: no ambient authority.** The library does no I/O. Its modules are
  compiled in as data and handed to the compiler through the injected
  `ModuleLoader` of SAFEX23 §7.3. `required_capabilities.json` declares
  nothing.
- **SFX-S5: composition never weakens a check** (SAFEX23 `SFX-C1`). A pattern
  using built-ins is checked as a whole.

## 2. Module names

Every module of this library is named `safex-std/…`: `safex-std/ipv4`,
`safex-std/uuid`, `safex-std/colour`, `safex-std/email`,
`safex-std/rfc3339`, `safex-std/semver`, `safex-std/number`,
`safex-std/hostname`, `safex-std/url` and `safex-std/mime`.

**`std/` is not used.** SAFEX23 §7.2 reserves `std/` for modules built into
the **core**, which the core never asks a loader for. These modules live in a
separate package, outside the core, and reach it through a loader, so they
need a name a loader is asked for. Moving a module to `std/` would be a change
of name and of this document.

Unlike `std/`, the `safex-std` prefix is protected by this library's loader,
not by the core (§3).

## 3. The loader, the lock and the built-in table

The Rust API of `rust/safex-std`:

| Item | What it does |
|---|---|
| `MODULES` | Every module: its name and its source text |
| `source(module)` | The text of one module, if it is one |
| `StdLoader::new()` | A `ModuleLoader` serving these modules and nothing else |
| `StdLoader::with_fallback(other)` | The same, passing every name outside `safex-std` to `other` |
| `pin(&mut lock)`, `lock()` | Record the SHA-256 of every module in a lock (SAFEX23 §7.4) |
| `BUILT_INS` | Every built-in, as a `BuiltIn` |
| `BuiltIn::named(name)` | One of them; `name()`, `module()` and `accepts()` read it |
| `BuiltIn::whole_text_source()` | A pattern that accepts a whole text of the form, captured as `value` |
| `BuiltIn::compile(options)` | That pattern, compiled with every module pinned |

`BuiltIn` is `#[non_exhaustive]` with private fields: only the library makes
one.

**The loader's rules.**
- A name that is `safex-std` or begins `safex-std/` is **never** passed to the
  fallback, known or not. An unknown one is `NotFound`. A caller's loader
  therefore cannot stand in for a built-in *through `StdLoader`*. A host that
  injects some other loader has no such guarantee; the lock is what protects
  it.
- A module longer than `max_bytes` is `TooLarge`.

**The lock.** The hashes are of the text the running build of the library
holds. A lock made by `lock()` therefore guards against a different loader
answering with other text, **not** against a changed build of the library. A
consumer that wants that keeps the lock it made and passes it back.
`BuiltIn::compile` pins with a fresh lock; `compile_with` pins only if the
caller says so.

## 4. The built-ins

For each: the normative source, the accepted language, the limits and what is
not checked. All languages are over Unicode scalar values. "Digit", "letter"
and "hex digit" are ASCII throughout. Every language below is a statement
about a **whole text** pattern; §5 covers searching.

### 4.1 Sets and set operations

The named sets, `or` and `except` of SAFEX20 §4.4 are part of the language. A
module cannot export a set, so the library adds no SafeX for them; it tests
them. SafeX v1 has no intersection of sets.

### 4.2 `ipv4_address` (`safex-std/ipv4`)

- **Source:** RFC 3986 §3.2.2, `IPv4address`.
- **Accepts:** four `dec-octet`s separated by `.`, each 0 to 255 written
  without a leading zero.
- **Refuses:** the other spellings `inet_aton` takes: fewer than four parts,
  octal, hexadecimal, a single number.
- **Not checked:** whether the address is private, loopback, link-local or
  otherwise special.

### 4.3 `uuid`, `versioned_uuid` (`safex-std/uuid`)

- **Source:** RFC 9562 §4.
- **`uuid`:** hex digits in groups of 8, 4, 4, 4 and 12, joined by `-`, either
  case. Any value, the Nil and Max UUIDs included.
- **`versioned_uuid`:** the same, with a version of 1 to 8 (first digit of the
  third group) and the RFC's variant (first digit of the fourth group `8`,
  `9`, `a` or `b`).
- **Left out:** braces, `urn:uuid:`, the form without hyphens.
- **Not checked:** that a version's fields make sense, or uniqueness. Nothing
  is normalized: compare values, not texts.

### 4.4 `hex_colour` (`safex-std/colour`)

- **Source:** CSS Color Module Level 4 §5.2.
- **Accepts:** `#` then exactly 3, 4, 6 or 8 hex digits, either case.
- **Left out:** named colours and colour functions.

### 4.5 `email_address`, `dot_atom_email_address` (`safex-std/email`)

- **Source:** WHATWG HTML, "valid email address"; for the second, also RFC
  5322 §3.2.3 `dot-atom-text`.
- **`email_address`:** `1*(atext / ".") "@" label *("." label)`, where a label
  is 1 to 63 letters, digits and hyphens with a letter or digit at each end.
- **`dot_atom_email_address`:** the same, with the local part a
  `dot-atom-text`.
- **Accepted, though it may surprise:** `email_address` takes `.a@b`, `a.@b`
  and `a..b@c`, as its source does. A domain may be numbers, such as
  `a@127.0.0.1`: the source's domain is labels, with no rule for the last.
- **Limits:** 63 a label. **No limit on the local part or the whole address**;
  SMTP's (RFC 5321 §4.5.3.1) are not applied.
- **Left out:** quoted local parts, comments, address literals, non-ASCII.
- **Captures:** `local`, `domain`.

### 4.6 `full_date`, `full_time`, `date_time` (`safex-std/rfc3339`)

- **Source:** RFC 3339 §5.6 (grammar) and §5.7 (restrictions).
- **`full_date`:** `YYYY-MM-DD`, **on the proleptic Gregorian calendar**, years
  0000 to 9999. Month lengths and leap years are a finite table in the
  pattern; no arithmetic happens at match time.
- **`full_time`:** `HH:MM:SS`, an optional `.` and one or more digits, then
  `Z`, `z` or `±HH:MM`. Hours to 23, minutes to 59, seconds to 60.
- **`date_time`:** a `full_date`, `T` or `t`, a `full_time`.
- **Limits:** none on the fraction's length.
- **Left out:** a space in place of `T`, which §5.6's note would allow.
- **Not checked: leap seconds.** `60` is accepted in any minute. Which
  instants had one is a table that grows by announcement. Offsets run to
  `±23:59`, not to the offsets any place uses; `-00:00` is accepted.
- **Captures:** `year`, `month`, `day`; `hour`, `minute`, `second`, `offset`;
  in `date_time`, the same under `date` and `time`.

### 4.7 `semantic_version` (`safex-std/semver`)

- **Source:** SemVer 2.0.0, its Backus-Naur grammar.
- **Accepts:** `major.minor.patch`, optional `-` pre-release identifiers,
  optional `+` build identifiers. Numeric identifiers have no leading zero.
- **Limits:** none. A number may not fit any integer type: a caller that
  parses one must check.
- **Left out:** a `v` prefix, ranges and comparisons.
- **Captures:** `major`, `minor`, `patch`, and `prerelease` and `build` when
  present.

### 4.8 `unsigned_integer`, `integer`, `decimal_number`, `json_number` (`safex-std/number`)

- **Source:** RFC 8259 §6 and its parts.
- **`unsigned_integer`:** `0`, or a digit 1 to 9 then digits.
- **`integer`:** an optional `-`, then an `unsigned_integer`.
- **`decimal_number`:** an `integer`, `.`, one or more digits.
- **`json_number`:** an `integer`, an optional fraction, an optional exponent
  (`e` or `E`, optional sign, one or more digits).
- **Left out:** `+`, leading zeros, `.5`, `1.`, `NaN`, `Infinity`, separators,
  other bases.
- **Not checked: size or precision.** These are forms, not values that fit a
  type.

### 4.9 `host_name` (`safex-std/hostname`)

- **Source:** RFC 1123 §2.1; the length from RFC 1035 §2.3.4.
- **Accepts:** labels joined by `.`, each 1 to **63** letters, digits and
  hyphens with a letter or digit at each end; **at most 253** characters; and
  **the last label starts with a letter**.
- **No address is a name.** RFC 1123 §2.1: "a valid host name can never have
  the dotted-decimal form #.#.#.#", since the last label is alphabetic.
  `127.0.0.1`, `169.254.169.254`, `999`, `2130706433`, `010.010.010.010`,
  `0x7f.0.0.1` and `0x7f000001` are refused. A WHATWG URL parser reads several
  of them as an address, so accepting one as a name would let it through a
  filter. "The last label holds a letter" would not do: `0x7f000001` does.
  The rule is stricter than the RFC's sentence, and is the one `http_url`
  uses for a domain.
- **Left out:** a trailing dot, `_`, non-ASCII.
- **Accepted:** `--` anywhere inside a label, `xn--` labels included; their
  punycode is **not** decoded or checked.
- **Not checked:** whether the name resolves, or **to what**. `localhost` and
  a name that resolves to a private address are both host names.

The 253 limit is a look-ahead at the start of the name: "there are not 254
name characters here". It counts the whole run of letters, digits, `-` and `.`
from that point, **including any after the name**. In a whole text pattern
`host_name ".z"`, the name may be at most 251 characters.

### 4.10 `http_url` (`safex-std/url`)

- **Source:** WHATWG URL Standard, "URL writing". This is a **subset**.
- **Accepts:**
  `("http" / "https") "://" host [":" port] *("/" segment) ["?" query] ["#" fragment]`,
  the scheme in either case.
  - **host:** an `ipv4_address`, or a domain: labels as in `host_name`, at
    most 63 each and 253 in all, the last starting with a letter, **no label
    with `--` as its third and fourth characters**, no `_`.
  - **port:** empty, or a number to 65535 with any number of leading zeros.
  - **segment, query, fragment:** URL code points and `%` followed by two hex
    digits. `?` ends a path; `/` and `?` may appear in a query or fragment.
- **Left out, though the standard allows them:** other schemes, opaque paths,
  relative URLs, IPv6 hosts, internationalized domains (the standard defines
  their validity by UTS #46, which is not a regular pattern), every label
  refused by CheckHyphens (`xn--` and any other `--` at 3 and 4), a domain
  whose last label starts with a digit but does not read as a number, a
  trailing dot. User names and passwords are refused, as the standard does for
  a valid URL string.
- **Not checked:** where the URL leads. An accepted URL may name a loopback or
  private address (`http://127.0.0.1/`, `http://localhost/`). **It is not a
  defence against server-side request forgery** (CWE-918) or open redirects
  (CWE-601).
- **Refusing is not rejecting by a browser.** A URL parser takes much more
  than the writing grammar. Validate the string this built-in accepted, and
  give the parser that same string.
- **Captures:** `scheme`, `host`, `port`, `path`, `query`, `fragment`.
- `explain` reports no issue. The check for **harmless** splits runs on a
  repetition holding a look-ahead with the look-ahead set aside, which can only
  find more splits, and finds none.

### 4.11 `mime_type` (`safex-std/mime`)

- **Source:** WHATWG MIME Sniffing, "valid MIME type string", which is RFC
  9110's `media-type` (§8.3.1, with §5.6.2, §5.6.4 and §5.6.6).
- **Accepts:** `token "/" token *( OWS ";" OWS [ token "=" ( token / quoted-string ) ] )`.
  OWS is space and tab.
- **Above ASCII:** only inside quoted strings, and only U+0080 to U+00FF,
  which is `obs-text` read one byte as one code point. **The C1 controls are
  in that range and accepted.** Nothing above U+00FF is.
- **Left out:** the recovery the WHATWG *parser* performs.
- **Not checked:** duplicate parameter names, registration with IANA.
- **Captures:** `type`, `subtype`, and `parameters` as one text (a capture
  cannot repeat).

## 5. Composition

**Scope.** A snippet has no scope (SAFEX23 §2). In a `whole text` pattern it
validates a value. In a search it finds the form wherever it starts,
**including inside a longer run**: an IPv4 search finds `56.1.1.1` inside
`256.1.1.1`, and a host-name search finds `x7f` inside `0x7f.0.0.1`. Say what
may surround it, and validate with `whole text`.

**Seams.** A pattern is checked as a whole, so two built-ins, or a built-in
and a neighbouring step, can be ambiguous together although each is not alone.
That is `SFX-AMBIG-001`.

**Windows** (`after`, `before` and their negations) are narrow (SAFEX21
§3.4).

| Inside a window | Built-ins |
|---|---|
| Accepted | `ipv4_address`, `uuid`, `versioned_uuid`, `hex_colour` |
| Refused, `SFX-IR-003`: it captures | **every capturing built-in**: `email_address`, `dot_atom_email_address`, `full_date`, `full_time`, `date_time`, `semantic_version`, `http_url`, `mime_type` |
| Refused, `SFX-IR-003`: it looks ahead or behind | `full_date_text`, `date_time_text`, `host_name`, `http_url_text`, `mime_type_text` (both MIME built-ins look behind, `after ";"`) |
| Refused, `SFX-LIM-003`: no bound on its length | `email_address_text`, `dot_atom_email_address_text`, `full_time_text`, `semantic_version_text`, `unsigned_integer`, `integer`, `decimal_number`, `json_number` |

`tests/compose.rs` pins the four rows.

### 5.1 Capture-free variants

A snippet with captures cannot be repeated (`SFX-CAP-002`), so a capturing
built-in alone cannot make a list. Each built-in `NAME` that captures has a
variant **`NAME_text`** in the same module:

`email_address_text`, `dot_atom_email_address_text`, `full_date_text`,
`full_time_text`, `date_time_text`, `semantic_version_text`, `http_url_text`,
`mime_type_text`.

- **Same language.** `NAME_text` recognises exactly the texts `NAME` does,
  with the same limits and the same omissions. The two are built from the same
  private snippets. A change to one that changes its language must change
  both.
- **No captures.** It may be repeated.
- **One naming scheme.** A new capturing built-in comes with its `_text`
  variant. A built-in that does not capture has none.

```text
use email_address_text from "safex-std/email"

pattern recipients:
    whole text
    email_address_text, repeated, separated by ", "
```

#### Splitting a list

To read the parts, a caller splits the accepted text at the separator and
gives each piece to the capturing built-in. **This is safe only when no item
can hold the separator, and the compiler refuses a list whose separator an
item can hold**: `SFX-AMBIG-004`, or `SFX-LIM-007` where it cannot finish the
check (SAFEX20 §7.5). Both are errors, not warnings.

| List | Compiler | Why |
|---|---|---|
| `mime_type_text separated by ", "` | `SFX-AMBIG-004` | `text/plain;x=", text/html, a/b;y="` is one type; splitting it yields `text/html`, which nobody wrote |
| `http_url_text separated by ","` | `SFX-AMBIG-004` | `http://a.com/?u=,http://evil.example` is one URL; it splits into two |
| `full_date_text separated by "-"` | `SFX-AMBIG-004` | one date splits into three pieces |
| `full_time_text separated by ":"` | `SFX-AMBIG-004` | one time splits into three pieces |

The check judges the list the pattern writes. A caller who splits at a string
other than the separator is outside it.

**Open (integration, 23 December 2026).** The same check also refuses the
built-ins `email_address`, `dot_atom_email_address`, `host_name` and
`http_url` (with their `_text` variants): it reads a domain label,
`letter or digit, optional (between 0 and 61 of …, letter or digit)`, as a
list whose separator can be empty. And it does not finish (`SFX-LIM-007`) on a
list of `http_url_text` at a space, tab, line break or `|`, which the table
below calls safe. Until both are fixed, the statements of this document about
those built-ins are not met.

**When a separator is safe.** Call the characters some item can consume the
variant's *alphabet*. A separator that holds, **exactly once**, a character
outside the alphabet is safe: that character then occurs in the text only
inside separators, at one offset, so every occurrence of the separator is one
that the list put there. So any single character outside the alphabet is
safe, and so is `, ` between URLs, for its space.

The alphabets are read off the grammar (a character is consumed only by a
literal or a set outside a look-ahead or look-behind). `tests/separators.rs`
puts **every Unicode scalar value** to each, and shows for each character in
an alphabet an accepted item that holds it.

| Variant | An item can hold: **not** safe to split on | `,` | `;` | space | tab | LF | `\|` |
|---|---|---|---|---|---|---|---|
| `email_address_text`, `dot_atom_email_address_text` | letters, digits, ``!#$%&'*+-./=?@^_`{\|}~`` | safe | safe | safe | safe | safe | **no** |
| `full_date_text` | digits, `-` | safe | safe | safe | safe | safe | safe |
| `full_time_text` | digits, `:.+-`, `Z`, `z` | safe | safe | safe | safe | safe | safe |
| `date_time_text` | the above and `T`, `t` | safe | safe | safe | safe | safe | safe |
| `semantic_version_text` | letters, digits, `.-+` | safe | safe | safe | safe | safe | safe |
| `http_url_text` | letters, digits, ``!$&'()*+,-./:;=?@_~%#``, and U+00A0 to U+10FFFD but for noncharacters | **no** | **no** | safe | safe | safe | safe |
| `mime_type_text` | tab, U+0020 to U+007E (space, `,`, `;` and `\|` among them), U+0080 to U+00FF | **no** | **no** | **no** | **no** | safe | **no** |

Letters and digits are ASCII. Of these six, **only LF or CR is safe for MIME
types**, and only a space, tab, LF, CR or `|` for URLs. `-` does not
separate dates, times or versions: `1.0.0-2.0.0` is one version that splits
into two.

- **Split at the separator itself.** A "split into lines" or "split on white
  space" function breaks at more: URLs can hold U+00A0, U+2028 and U+3000, and
  a quoted MIME value can hold U+00A0 and U+0085.
- **Lists of MIME types in HTTP style** (`text/html, text/plain;q=0.9`) need a
  real parser that understands quoted strings. No split is safe on them.
- The same argument covers a list of a built-in that does not capture.

## 6. Performance and budgets

Work is linear in the input for every built-in, with very different factors.
Budgets are the VM's defaults, and there are **two step budgets**:

| Calls | Step budget per call |
|---|---|
| `is_match`, `find` | `max_match_steps` = **100,000,000** |
| `find_all`, `split`, `replace` | `max_iteration_steps` = **200,000,000** |

A call is also held to 1 MiB of input, and `find_all`, `split` and `replace`
to 100,000 matches.

**Metered steps a byte** (SAFEX21) on the worst text found for each built-in,
to the nearest step. They are measurements, **not bounds**, and are not
proved: a text nobody tried may cost more.

A text is a prefix, a unit repeated to 64 KiB, and a suffix. The worst were
looked for by trying every unit of one or two tokens of each format's alphabet,
then hill-climbing with restarts over prefix, unit and suffix on inputs of
4 KiB (units to 700 characters), then sweeping the lengths of labels and runs;
the winners were measured at 64 KiB. `tests/costs.rs` holds each shape, and
also a shape for each significant path of each built-in (build metadata,
parameters, escapes, ports, leap days and so on), and pins every one to a tenth
of a step. "Bounded" means the format has a longest text, so validating costs
no more for a longer input.

| Built-in | Validating a whole text | Searching | `explain` P |
|---|---:|---:|---:|
| `ipv4_address` | bounded | 29 | 122 |
| `uuid`, `versioned_uuid` | bounded | 36 | 139, 137 |
| `hex_colour` | bounded | 23 | 98 |
| `email_address` | 28 | 52 | 817 |
| `email_address_text` | 17 | 34 | 781 |
| `dot_atom_email_address` | 28 | 59 | 844 |
| `dot_atom_email_address_text` | 17 | 41 | 808 |
| `full_date` | bounded | 38 | 1,012 |
| `full_date_text` | bounded | 17 | 946 |
| `full_time` | 22 | 63 | 164 |
| `full_time_text` | 11 | 22 | 60 |
| `date_time` | 32 | 125 | 1,416 |
| `date_time_text` | 11 | 23 | 1,002 |
| `semantic_version` | 45 | 67 | 272 |
| `semantic_version_text` | 22 | 22 | 122 |
| `unsigned_integer` | 8 | 12 | 16 |
| `integer` | 8 | 14 | 18 |
| `decimal_number` | 8 | 15 | 25 |
| `json_number` | 14 | 20 | 40 |
| `host_name` | bounded | **1,274** | 326,136 |
| `http_url` | 84 | 93 | 326,845 |
| `http_url_text` | 45 | 45 | 326,641 |
| `mime_type` | 58 | 75 | 212 |
| `mime_type_text` | 33 | 51 | 146 |

**The `explain` column** is what `explain` states for the built-in searched
`anywhere in the text`, with the built-in captured; for `whole text` it is
P + 2. With N the length of the input in **characters**, not bytes:

- `is_match` and `find` need at most P × (N + 1) steps;
- `find_all`, `split` and `replace` need at most 3 × P × (N + 1) steps, while
  the memo of dead states fits in the workspace budget (SAFEX21).

This bound is **modelled, not proved**. It is the safe figure for sizing a
budget. The measured figures in the other columns are the typical worst case:
far lower for most built-ins, and no promise about a text nobody tried.
`tests/costs.rs` pins every P.

- **`host_name` in a search is the expensive one:** its 254-character
  look-ahead at every start costs that over a long run of name characters.
  Under the default budgets, over such text:
  - `find` and `is_match` complete up to **about 78,000 bytes**: a run of
    79,000 `a` already ends in `MatchSteps limit exceeded`;
  - `find_all`, `split` and `replace` complete up to **about 157,000 bytes**
    (about 153 KiB).

  Both depend a little on the text, and beyond them the call returns a typed
  budget error. Ordinary text, with spaces between names, costs about 30.
- `explain` bounds a `host_name` pattern at `326138 x (N + 1)` for a whole
  text or each line, `326136` anywhere in the text and `326137` at the start of
  the text (with the built-in captured).
- `http_url` has the same look-ahead, so `explain` gives it a bound of the
  same size. It only runs after `://`, and nothing measured comes near it.
- **Others near a budget at 1 MiB** (1,048,576 bytes):
  - `date_time` in a search **passes** `max_match_steps`: 125 steps a byte on a
    long fraction is about 131,000,000, so `find` and `is_match` complete up to
    about 800,000 bytes of it. `find_all` stays within its budget.
  - `http_url` comes close. `find_all` costs about 97,800,000 steps on its
    worst text, within its budget of 200,000,000; the dearest `find` measured
    is about 88,000,000 of its 100,000,000 (a long port of zeros), and
    validating that text as a `whole text` costs the same.
  - No other built-in reached 71,000,000 with `find` or `is_match` on the
    shapes of `tests/costs.rs` stretched to 1 MiB.
- **A search with many small matches** can reach the match budget before the
  step budget.

**Guidance.** Validate with `whole text`. To search large untrusted input for
host names or timestamps, cut it into pieces first (lines, fields), or set
budgets for the size you accept. A budget running out is an error, never "no
match": treat it as a refusal.

## 7. Versioning

A module states `safex 1`. A change to the language of a built-in is a change
of behaviour for its users: it needs a change here, a changelog entry and new
vectors. A lock records each module's hash, so a consumer that keeps its lock
sees the change as `SFX-MOD-004`.

## 8. What the library does not do

- It does not parse a value into a type, normalize it or compare it.
- It does not check existence, reachability, ownership or safety of anything
  named.
- It has no built-in for IPv6, internationalized domains, general URIs or
  email as RFC 5322 defines it.

## 9. Evidence status

Labels are those of
[SAFEX21 §12](SAFEX21-pattern-vm.md#12-evidence-status): `modelled` means the
claim is argued here and tests exercise it, with nothing proving it;
`not-live` means it has not been built or checked. **No claim here is proved,
and none may be published as safe or verified.** The oracles are hand-written
by the author of the modules from the same documents, so a misreading of a
standard can pass both.

| Claim | Evidence that exists | Status |
|---|---|---|
| Each built-in accepts exactly the language of §4 | Hand-checked vectors; differential against a Rust recognizer written from the standard, on random text and near misses, with a wrong recognizer it must catch; exhaustive sweeps over small alphabets for some | `modelled` |
| Each `_text` variant has the language of its built-in | Equal lowered IR once capture nodes are removed; differential against the built-in and the recognizer | `modelled` |
| Work is linear in the input | Metered steps to 512 KiB on hostile shapes; `explain` | `modelled`; no `bound` proof |
| The §6 figures | `tests/costs.rs` pins every row, every `explain` P and the `find` and `find_all` cut-offs; the worst shapes came from every unit of one or two tokens, hill-climbing with restarts (units up to 700 characters) and sweeps over label and run lengths, which finds no maximum | `modelled` |
| A budget breach is a typed error | Tests of the built-ins under default budgets; the VM's own claim (SAFEX21 §12) | `not-live` |
| Composing built-ins weakens no check | Tests of seams, windows, repetition and lists | `modelled` |
| The §5.1 separator table | Every scalar value against each variant's lowered pattern, a witness item for each character held, split round trips for safe separators and counterexamples for unsafe ones | `modelled` |
| The `safex-std` prefix never reaches a fallback loader, and the lock refuses altered text | Unit tests | `modelled` |
| No panic on any input | A fuzz target for each built-in: byte mutation, no code coverage, short campaigns in the build | `modelled`; weak |
| The library does no host I/O | `required_capabilities.json` declares none; no capability audit has run | `not-live` |

## 10. CWE matrix

| CWE | How it is met | Tests | Left open |
|---|---|---|---|
| 20 improper input validation | Each language is stated exactly and tested from the standard | Vectors, differential, sweeps | A form is not a meaning; no proof |
| 185, 186 wrong or over-narrow regex | No hand-written expression; structure in named snippets; both accept and reject vectors | As above | A misread standard |
| 1286 improper syntax validation | Calendar, label, port and address-form rules are in the pattern | Edge tests for each limit | Leap seconds |
| 190, 197 numeric overflow | **Not addressed**: numbers and versions have no size limit | none | The caller's parser must check |
| 436 interpretation conflict | The compiler refuses a list that splits two ways at its own separator (SAFEX20 §7.5); §5.1 states which separators are safe | `tests/separators.rs` | A caller who splits at another one |
| 248 uncaught exception | The crate denies `unwrap`, `expect` and `panic` outside tests and forbids `unsafe` | Fuzz targets | Dependencies are not covered by those lints |
| 400, 1333 resource use | Linear VM; budgets; typed errors | Work-against-length tests | §6: large factor for `host_name` searches; `date_time` passes the `find` budget inside 1 MiB |
| 601, 918 redirect and request forgery | **Not addressed**. `host_name` refuses address forms, which closes one bypass of a name check, and no more | Negative vectors | Names that resolve to private addresses; DNS rebinding; `http_url` accepts address hosts by design |
| 829 untrusted component | Modules are compiled in; `StdLoader` never delegates a `safex-std` name; lock | `tests/loader.rs`, `tests/compose.rs` | A host's own loader without a lock |
| 22 path traversal | The library opens no file; module names are validated names (SAFEX23 §7.2) | SAFEX23's tests | A host's own loader |

## Standalone component qualification

Deliver the standard built-ins as embedded, ordinary SafeX modules on the
qualified language front end. Preserve the existing runtime source, module
text, pins, validation oracles and bounded default tests from the reviewed
warehouse. Register only this crate in the Rust workspace/lockfile. The crate
adds no third-party dependency or host-backed loader. Its empty capability
manifest describes embedded data and an explicitly injected fallback loader.

Both platform BUILD files run the capability analyzer before tests. Validate
the package BUILD, formatting, all-target Clippy, dependency policy and module
pin/validator evidence on this extracted parent. Resolve any actual analyzer or
compatibility finding without weakening enforcement. The language parent's
scoped test oracle grant is retained unchanged; no additional grant is implied.
The child PR opens only after its parent merges and the squash is incorporated.
