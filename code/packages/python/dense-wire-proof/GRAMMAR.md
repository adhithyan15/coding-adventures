# Dense wire v1

Dense wire has four independent evidence owners. All source ranges use absolute
half-open UTF-8 byte offsets into the original note.

## Physical layout

A note consists of UTF-8 lines separated by LF, with an optional final LF. It
may start with a display line `;text`. Next comes exactly one target line
`@subject/encounter`, then zero or more frames
`!subject/encounter[cell|cell]`. The leading frame byte is `!` (report),
`~` (reference) or `#` (question). An empty frame `[]` is valid. Each line
excludes its LF from the line ranges. Spaces outside the display text and cell
literals, blank lines, and CR are invalid.

Each key is 1–16 UTF-8 bytes. The first Unicode code point must have a general
category beginning with L or N. After that, characters in category L, M or N,
ASCII underscore, and ASCII hyphen are allowed. Identity equality compares
keys byte for byte, including case and Unicode spelling.

A cell contains a two-byte lowercase ASCII field code, a one-byte state opcode,
and a 1–72 byte literal. The display literal has a 1–48 byte limit and the same
character rules. Literals may contain Unicode characters from categories L, M,
N, P, S and Zs, except the ASCII delimiters `[`, `]` and `|`. They begin and
end with a non-whitespace character. The proof follows the field and state
codes, treating literals as opaque.

## Field and state codes

| Code | Field | Owner | `+` | `-` | `?` |
| --- | --- | --- | --- | --- | --- |
| `sw` | sweating | symptom | present | absent | uncertain |
| `dy` | dyspnea | symptom | present | absent | uncertain |
| `cp` | chest_pressure | symptom | present | absent | uncertain |
| `cf` | confusion | symptom | present | absent | uncertain |
| `uw` | unilateral_weakness | neuro | present | absent | uncertain |
| `sc` | speech_change | neuro | present | absent | uncertain |
| `gl` | glucose | measurement | low | not_low | uncertain |
| `ec` | ecg | measurement | concerning | nonconcerning | uncertain |
| `so` | sudden_onset | timeline | present | absent | uncertain |
| `kw` | last_known_well | timeline | present | absent | uncertain |

## Caller geometry

- `input` is the original text. The runtime encodes it as UTF-8.
- `target.span` covers the complete target line. `subject_span` and
  `encounter_span` cover their exact keys.
- `frames[].span` covers the entire frame through the closing bracket.
  `heading_span` covers the role and keys up to the opening bracket.
  `role_span` covers the leading role byte. `subject_span` and
  `encounter_span` cover the respective original keys.
- `frames[].cells[].span` covers a complete cell without any delimiter.
  `field_span`, `state_span`, and `literal_span` are consecutive,
  nonoverlapping intervals that together cover the cell.
- `predictions[]` contains the model's `owner`, `field`, `value`, and
  `cell_span`. A proposal whose range is valid but fails to identify a complete
  cell receives a native rejection.

Supply every frame and every nonempty cell, including reference or question
material. The geometry validator checks the entire original input before ADJ
evaluates report scope, conflicts, and proposal agreement.

## Runtime limits

Before native execution the package accepts up to 8,192 original UTF-8 bytes,
24 frames, 32 cells total, and 128 submitted proposals. Each proposal label
may use up to 64 UTF-8 bytes. The caller-supplied rule resource has a 32,768-byte
limit. Native output may use up to 16 MiB of UTF-8 JSON, with up to 256 citations
per answer. A limit violation fails the request instead of truncating its
evidence. Proposal order and exact duplicate proposals have no effect on the
deterministic invocation.
