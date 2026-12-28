# mosaic-kit-dump

Writes down what each Mosaic **kernel primitive** means, so MosaicBook can show
it (UI97 brick 3).

A kernel primitive such as `HostButton` has no `.mil` package, so MosaicBook
cannot compile a preview of it. This tool renders the primitive through the
recording kit and records three things for each story:

- the **outline**: the semantic tree, node by node;
- the **reader transcript**: what a screen reader would say;
- the **findings** of `mosaic-a11y-check`.

```text
 Primitive::ALL ──► stories ──► mosaic-kit-fake ──► SemanticTree ──► mosaic-a11y-check
                                                        │
                                                        ▼
                       mosaicbook-server/kernel/{roster.kroster, <Primitive>.kdump}
```

## Usage

From `code/packages/rust`, to regenerate the committed files:

```bash
cargo run --locked -p mosaic-kit-dump -- ../../programs/go/mosaicbook-server/kernel
```

`tests/committed.rs` fails when the committed files differ from what the tool
writes, when one is missing and when an extra file is there. The build tool
runs it when those files change.

## The stories

**Button**

| Story | What it holds |
|---|---|
| Enabled | an authored name |
| Disabled | the same button, disabled: said as "dimmed" |
| Long name | a name at the 1,024-byte cap, and one byte over it |
| Hostile name | markup, quotes, newlines, a path, right-to-left text, direction marks, a bidirectional override and isolate, invisible text, and a 100,000-byte string |

**Text**

| Story | What it holds |
|---|---|
| Plain | static text, and text bound to user and remote values |
| Empty | nothing, and only white space: both refused |
| 4,096 characters | at the cap, one over, and a 100,000-byte string |
| Right to left | Hebrew, and Arabic with digits |
| Hostile marks | bidirectional override, zero-width characters, a stack of combining marks, a newline, `<script>` |

**Heading**

| Story | What it holds |
|---|---|
| Levels 1 to 3 | each level, and 0 and 4 refused |
| Outline | levels in order, and a skipped level with its finding |
| Empty | refused |
| 4,096 characters | at the cap |
| Hostile | right-to-left letters, a bidirectional override, a newline and markup |

**Column**, **Row** and **Group**

| Story | What it holds |
|---|---|
| Column: text, children, empty, deep, wide | a column of text; one child and 100; an empty column and its finding; 63 levels and 64; 1,025 children |
| Row: mixed, empty | text and a button; an empty row |
| Group: named, unnamed, nested, empty, hostile name | authored and typed names; structure only; a group in a group; a name with nothing in it; markup, an override and invisible text |

Run-time names and content go through `name_from_host` and `shown_from_host`, so each case shows what a kit does
today: the text is cleaned, or refused with its reason.

Adding a primitive to `Primitive::ALL` stops this crate compiling until the
primitive has stories (the `match` in `catalogue` is exhaustive).

## The format

Version 1, documented at the top of `src/lib.rs`: lines of TAB-separated
fields in pure ASCII, with every other character written as `\u{hex}`. It holds
no path. A heading's `node` line has a seventh field, its level. It is bounded:
256 KiB and 4,096 lines a file, 64 KiB a line, 16,480 bytes a field (a
4,096-character text and what a reader says after it).

## What it does not claim

The checker is version 0. No finding means version 0 found nothing, not that
the primitive is accessible. Nothing is drawn and no platform is involved.

## Capabilities

The library takes a writer and has no host access. The binary reads its one
argument and writes into that directory (`required_capabilities.json`).
