# mosaic-text-ingest

One place that turns run-time text (bytes or `&str`, from a host, a person or
an agent) into a bounded, tagged value
([UI97](https://github.com/adhithyan15/coding-adventures/issues/23988) brick 6,
issue #24006). Contract:
[`mosaic-text-ingest.warrant`](../../../specs/contracts/mosaic-text-ingest/mosaic-text-ingest.warrant).

## Where it fits

```text
 host / person / agent ──► mosaic-text-ingest ──► mosaic-kit (names)
                               ▲                   later: HostInput values,
                 mosaic-semantics (Origin, marks)  agent SetValue text
```

## Use

```rust
use mosaic_text_ingest::{ingest_bytes, Limits, Origin, Overflow, Shape, Utf8};

let limits = Limits {
    max_bytes: 200,
    max_chars: 80,
    shape: Shape::Block,
    utf8: Utf8::Replace,
    overflow: Overflow::Truncate,
    ..Limits::default()
};
let text = ingest_bytes(b"one\r\ntwo\xff", Origin::Remote, &limits)?;
assert_eq!(text.as_str(), "one\ntwo\u{fffd}");
```

`IngestedText` has no other constructor. It gives `as_str`, `origin`, `limits`
and `truncated`; its `Debug` output does not show the text.

## Limits

| Field | Default | Meaning |
|---|---|---|
| `max_input_bytes` | 65536 | raw input; refused before anything is read |
| `max_bytes` | 16384 | output, UTF-8 bytes |
| `max_chars` | 4096 | output, Unicode scalar values |
| `shape` | `Line` | `Label` (collapse and trim), `Line` (spacing kept), `Block` (`\n` and tab kept) |
| `utf8` | `Refuse` | or `Replace` with U+FFFD |
| `overflow` | `Refuse` | or `Truncate`, reported by `truncated()` |

`Limits::label(n)` is a label of at most `n` bytes.

## Character policy

| Characters | `Label` | `Line` | `Block` |
|---|---|---|---|
| LF, CR, CR LF, VT, FF, NEL, U+2028, U+2029 | joins the white-space run | one space | one `\n` |
| TAB | joins the run | space | tab |
| other Unicode spaces | joins the run | kept | kept |
| U+200B zero-width space | joins the run | space | space |
| U+00AD, U+180E, U+200E, U+200F, tags U+E0000 to U+E007F | removed | removed | removed |
| NUL, other C0, DEL, C1 | refused `Control` | same | same |
| U+061C, U+202A to U+202E, U+2066 to U+2069 | refused `BidiControl` | same | same |
| U+034F, U+17B4/5, U+2060 to U+2065, U+206A to U+206F, U+FEFF, U+FFF0 to U+FFFC, U+13430 to U+1343F, U+16FE4, U+1BCA0 to U+1BCA3, U+1D173 to U+1D17A, unassigned ignorables in plane 14 | refused `InvisibleFormat` | same | same |
| noncharacters | refused `Noncharacter` | same | same |
| private use | refused `PrivateUse` | same | same |
| everything else, including ZWNJ, ZWJ, variation selectors | kept | kept | kept |

**Removal forms nothing new.** A removal never forms a new grapheme, flag,
syllable or conjunct; plain letters on either side may join, matching how the
text already renders (`pass<soft hyphen>word` is `password`, and so is the same
in Cyrillic, Greek, Arabic or Hebrew). **Any deny-list must run after ingest**,
on the output. (U+180E is the exception to "already renders": it shapes the
letter before it in Mongolian.)

The input is refused (`Reattach`) if a removed or replaced character is
followed by a mark, variation selector or joiner, and (`Fusion`) if removing it
would form one of: a flag, a skin-toned or ZWJ emoji, a Korean syllable, a
conjunct after a virama, or a grapheme made by a prepending sign, a halfwidth
sound mark or Thai/Lao SARA AM. The lists are in `src/policy.rs`. The virama
list matches Unicode 17 and a test holds it to `unicode-normalize`; the others
are hand-written and do not update themselves.

## Choices and their limits

- **Tags** are the semantic tree's `Origin`: `User` or `Remote`. There is no
  `Agent` tag today. Until one exists, agent text should enter as `Remote`,
  which an agent does not read back by default.
- **Truncation** keeps marks, selectors, joiner sequences, emoji modifiers,
  flag pairs and Hangul jamo whole. It is not a full UAX 29 implementation: it
  can split an Indic conjunct.
- **Offsets.** `NotUtf8 { at }` counts input bytes. `Forbidden { at }` counts
  bytes of the cleaned text.
- **Not a name check.** A value may hold blank letters, stacked marks or
  look-alike letters. Names also pass `mosaic-semantics`'s rule. Look-alike
  names (#23967, parts 2 and 3) are not addressed here.
- **The memory hook approves a size only.** `Memory::grant` never sees the
  buffer; the crate allocates it, empty.
- **Not an escaper.** A sink that builds markup, SQL or a shell command still
  has to encode for that sink (CWE-116).

## Not yet

Both become requirements with brick 7, the first consumer that is not a name:

- a bound on invisible runs (variation selectors, joiners, stacked marks);
- an option to require at least one visible character.

Also not yet: a drift guard for the prepending signs, the Kirat Rai vowels and
the other grapheme-break ranges (hand-written from Unicode 16.0). The
repository has no grapheme-break table to check them against.

## Promises and how they are checked

| CWE | Concern | Test |
|---|---|---|
| 20 input validation | every scalar value has one verdict | `unit.rs`: `every_scalar_value_has_a_verdict_consistent_with_the_name_rule`, `each_refused_category_is_named` |
| 130 length mismatch | caps in bytes and chars hold together | `exhaustive.rs`, `properties.rs`, `sat.rs` |
| 176 encoding of Unicode | removal, truncation, idempotence | `a_removal_that_would_change_the_text_is_refused`, `truncation_is_flagged_and_keeps_characters_whole`, `tests/common` |
| 400 resource use | one bounded allocation; oversized input unread | `faults.rs`, `fuzz.rs` (allocation budget) |
| 838 wrong encoding for output context | bad UTF-8 is refused or replaced, never guessed | `invalid_utf8_is_refused_or_replaced` |
| 1284 specified quantity | caller's caps refuse at one past | `each_cap_refuses_at_one_past_and_accepts_at_the_cap` |

`sat.rs` proves the admission rule for all 64-bit values and checks the proof
with `drat-check`. The induction starts from an empty string the crate creates
itself. The circuit is a hand transcription of `admits`; a second
test ties the two on a complete 8-bit domain. `exhaustive.rs` runs the real
code on every string of up to three of 19 characters at every byte cap 0 to 13
and character cap 0 to 4.

## Capabilities

None. See `required_capabilities.json`.

## Development

```sh
cargo test -p mosaic-text-ingest --locked
cargo clippy -p mosaic-text-ingest --locked --all-targets -- -D warnings
```
