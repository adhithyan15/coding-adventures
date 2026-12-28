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

The list has no rows: the committed corpus is clean since pull requests 23315
and 23304. A row, when one is added, is `case, check, verdict, detail, link`: a
failure of today's decoders, how bad it is, and the pull request that fixes it.
Numbers in the detail are ceilings and any other text must match, so a worse or
different failure in the same place still fails the run. When every prefix is
tried (the default), a number that has dropped below its ceiling also fails the
run until the row is tightened. Whoever merges that fix deletes the rows in the
same change (the stale-row rule makes CI insist).

## What the adapters report

| decoder | entry point | damage |
|---|---|---|
| JPEG | `decode_jpeg_detailed` | `truncated` or `corrupt`: the picture is kept and marked damaged, and `ingest` refuses it |
| GIF | `try_decode_gif_with_limits` | none: a damaged file is refused or not noticed |

## Running decoder programs

Tools must be named by absolute path. They get an empty environment, their own
process group (killed on timeout) and bounded output. A tool that exits 0 but
writes to standard error makes its case `inconclusive`.

Two limits remain:

- **Directory race.** The store checks a name, then the canonical parent
  directory, then opens. It does not open relative to a directory handle, so
  another local process that can already write the gallery directory could
  swap a parent in between. Do not run a command on a directory that someone
  hostile can write.
- **`setsid`.** The timeout kills the tool's process group. A child that the
  tool moves into a new session with `setsid` leaves that group and survives.
  The run still fails, as `inconclusive`.

## Contracts

- Warrant: [`code/specs/toy-gallery.warrant`](../../../specs/toy-gallery.warrant) (parsed and
  type-checked; no evidence bindings).
- CWE declaration: [`code/specs/toy-gallery.hardening.json`](../../../specs/toy-gallery.hardening.json);
  each discharged row has a `cwe_<id>_` test in `tests/`.
- Specification: [IC19](../../../specs/IC19-toy-gallery-dogfood.md).
