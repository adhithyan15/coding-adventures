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
toy-gallery sweep --corpus ROOT --list files.txt \
  --require corpus/required-structures.txt --djpeg /usr/bin/djpeg \
  --giftext /usr/bin/giftext --giftopnm /usr/bin/giftopnm \
  --pngtopam /usr/bin/pngtopam
```

`ingest` stores the original, a PNG export, a 64-pixel thumbnail and a record,
named by the file's SHA-256. `check` exits 1 on any failure that is not in the
known list and on any listed row that no longer fails.

## The nightly lane

`corpus/corpora.tsv` pins about 240 MB of openly licensed real files.
`.github/workflows/toy-gallery-nightly.yml` fetches and verifies them
(`fetch.sh`), opens the source tarballs (`unpack.sh`), derives JPEG structures
the photographs lack (`derive.sh`), lists everything (`list.sh`) and runs
`sweep`. Each list line is a file name under `--corpus`, optionally a tab and
the file's restart-free twin. A missing tool, a wrong version, a checksum
mismatch, a decoder disagreement or a required structure that no file holds
fails the run; no required check is skipped. It is never run on pull requests.

To run it locally, install the packages in `corpus/apt-tools.lock`, then run the
workflow's commands with a scratch directory in place of `$RUNNER_TEMP`.
See `corpus/ATTRIBUTION.md` for licences; three of the corpora are fetch only
and nothing from them may be committed.

## known.tsv only shrinks

The list has no rows: the committed corpus is clean since pull requests 23315
and 23304. A row, when one is added, is `case, check, verdict, detail, link`: a
failure of today's decoders, how bad it is, and the pull request that fixes it.
Numbers in the detail are ceilings and any other text must match, so a worse or
different failure in the same place still fails the run. When every prefix is
tried (the default), a number that has dropped below its ceiling also fails the
run until the row is tightened; for `pixels` rows only against the committed
reference pixels, since a live `djpeg` or GIF tool of another version may differ
a little. Whoever merges that fix deletes the rows in the same change (the
stale-row rule makes CI insist).

## What the adapters report

| decoder | entry point | damage |
|---|---|---|
| JPEG | `decode_jpeg_detailed` | `truncated` or `corrupt`: the picture is kept and marked damaged, and `ingest` refuses it |
| GIF | `try_decode_gif_with_limits` | none: a damaged file is refused or not noticed |
| PNG | `png::decode_png_rgba` | none, likewise; `sweep` only |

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
