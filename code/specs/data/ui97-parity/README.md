# UI97 Code 39 parity corpus

UI97 rebuilds the Code 39 Visualizer on the Rust stack and then deletes the
React page. This directory keeps what the old page did, so the comparison
outlives it (UI97 §4.1, checks P1 and P2; brick 26).

| File | What it is |
|---|---|
| `code39-parity.tsv` | the corpus: input values and what the old page showed |
| `generate.parity.tsx` | the generator |
| `generate.sh` | runs the generator |

The Rust side is held to it by `code/packages/rust/code39/tests/ui97_parity.rs`.

## This is one-off

The corpus was generated **once**, from the TypeScript page and packages. It is
evidence about the old implementation, not a snapshot to refresh. If a Rust
test fails, do not regenerate the file to make it pass. Once UI97 D1 deletes
`code39-visualizer`, the generator can no longer run; the file stays.

The build tool picks tests by changed package path, so a change to this file
alone does not rebuild `code39`. Run `cargo test -p code39` after touching it.

## Regenerating

Only while the page still exists. From the repository root, install the page's
dependencies with the commands its `BUILD` file uses (everything but the build
and test steps; all output is ignored by git), then run the generator:

```bash
(cd code/programs/typescript/code39-visualizer &&
  grep -vE '^(npm run build$|node |npx )' BUILD |
  while IFS= read -r line; do (eval "$line") </dev/null || exit 1; done)
code/specs/data/ui97-parity/generate.sh
```

It was generated with Node 22 and the versions in the lock files. Running it
again gives the same bytes.

## Where the values come from

For each input the generator renders the real `App` of the old page, types the
value into its field, and reads the status line, the statistics list and the
character cards out of the DOM. The scene comes from `layoutCode39` of
`@coding-adventures/code39` with the options the page passes, and the generator
checks that the SVG on the page holds exactly those bars.

## Format

UTF-8, one record per line, fields separated by tabs. Lines starting with `#`
are comments. In a field, anything outside printable ASCII, the backslash, and
a leading or trailing space are written `\u{hex}`.

| Record | Fields |
|---|---|
| `format` | name and version |
| `symbol` | a character (`*` and the 43 others) and its pattern, `N` narrow, `W` wide |
| `accepts` | a code point (hex) that is valid on its own, and what it normalizes to. All of Unicode was tried |
| `case` | the case name; the records up to `end` belong to it |
| `value` | the text typed into the field |
| `status` | `ok` or `error`, then the sentence the page showed |
| `normalized` | the "Normalized" row |
| `stats` | the "Encoded chars", "Runs", "Bars", "Spaces" and "Scene" rows |
| `scene` | total width in modules, height in pixels, the module where the first bar starts, then one digit per element: bar width, gap, bar width, ... bar width |
| `label` | the scene's text alternative |
| `divergence` | only on a case where Rust is meant to differ from the old page: the reason. The records above it still say what the old page did |
| `eof` | how many `symbol`, `accepts` and `case` records there are |

A refused value has no `normalized`, `stats`, `scene` or `label`: the page
showed none. The old page's "Renderer" row is not recorded, because the new
screen has no renderer toggle. One module is 4 pixels.

## The cases

`default`, `empty`, each of the 43 characters alone, the whole alphabet both
ways, lowercase and mixed case, spaces, characters whose uppercase form is in
the table (`ß`, ligatures, dotless i, long s), refused values (`*`, punctuation,
non-ASCII, control characters, and which of two bad characters is reported),
and the two long values below.

## What Rust is checked for now, and what waits for brick 28

Checked today: the scene (P1), the normalized value, the statistics, the
character table, which values are refused, and which character is named.

Pinned here for **UI97 brick 28** (`code39-mosaic-app`) to assert:

- `status`: the sentence on screen, for both `ok` and `error`. The error
  strings in the `code39` crate are **not** these sentences: they start with a
  lowercase letter, and they escape a quote, backslash, control character or
  no-break space where the page showed the character itself. The app core must
  not pass them through unchanged;
- the text formatting of the statistics rows and card captions
  (`Start / Stop`, `Character N`).

## Documented divergence: the 4096-character limit

The old page has no length limit. The Rust layout refuses a label longer than
4096 characters (counted after uppercasing, so `ß` counts twice) with
`Barcode1DError::LabelTooLong`. This is the one documented divergence from P1,
and the owner approved it on 2026-12-29:

- real scanners read a few dozen characters;
- the limit bounds the size of the scene built from untrusted input.

`longest-accepted` (4096) matches exactly. `one-past-rust-cap` (4097) carries a
`divergence` record: the corpus keeps the scene the old page drew, and
`p1_divergence_one_past_the_cap_is_refused_where_the_old_page_drew_it` checks
that Rust refuses the value. It is the only case left out of the P1 scene
comparison; P2 still checks its normalized value, statistics and character
table.
