# toy-gallery

IC19: an Instagram-like toy that runs Venture's JPEG and GIF decoders the way
an application would, and a `check` command that judges them against
independent reference decoders.

## Usage

```sh
toy-gallery ingest --gallery ./posts --caption "first post" cat.gif
toy-gallery check --corpus ../../../packages/rust/gallery-corpus/fixtures --known known.tsv
toy-gallery check --corpus DIR --djpeg /usr/bin/djpeg \
  --giftext /usr/bin/giftext --giftopnm /usr/bin/giftopnm
```

`ingest` stores the original, a PNG export, a 64-pixel thumbnail and a record,
named by the file's SHA-256. `check` exits 1 on any failure that is not in the
known list and on any listed row that no longer fails.

## known.tsv only shrinks

Each row is `case, check, verdict, detail, link`: a failure of today's
decoders, how bad it is, and the pull request that fixes it. Numbers in the
detail are ceilings and any other text must match, so a worse or different
failure in the same place still fails the run. Whoever merges that fix deletes the rows in the same change (the
stale-row rule makes CI insist) and switches `src/codecs.rs` to the decoder's
damage-reporting entry point.

## Running decoder programs

Tools must be named by absolute path. They get an empty environment, their own
process group (killed on timeout) and a bounded output. The gallery directory
is assumed not to be written by a hostile local process while a command runs;
see IC19, "What P0 built differently".

## Contracts

- Warrant: [`code/specs/toy-gallery.warrant`](../../../specs/toy-gallery.warrant) (parsed and
  type-checked; no evidence bindings).
- CWE declaration: [`code/specs/toy-gallery.hardening.json`](../../../specs/toy-gallery.hardening.json);
  each discharged row has a `cwe_<id>_` test in `tests/`.
- Specification: [IC19](../../../specs/IC19-toy-gallery-dogfood.md).
