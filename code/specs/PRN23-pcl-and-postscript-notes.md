# PRN23 — PCL and PostScript printers: notes

| Field | Value |
|---|---|
| Crates | `pcl` (dialect), `postscript-passthrough` |
| Layer | L4, both implement [PRN03](PRN03-printer-dialect.md) |
| Parent | [PRN00](PRN00-composable-print-stack.md) |
| Status | **Specified only**, notes rather than a full design; lowest priority |
| `no_std` | `no_std + alloc` |

Many office printers (from several makers) accept PCL or PostScript over USB or
TCP 9100, often alongside IPP. Prefer IPP (PRN22) where it is offered: it has
job identity and completion. These dialects cover devices without it.

## PCL

- Raster: PCL 5 raster graphics (`ESC * r`, `ESC * b # W`) in pages ending with
  form feed; `Mono1`, optionally run-length compressed.
- Job envelope and status through PJL: `ESC %-12345X@PJL`, `@PJL JOB
  NAME="tag"`, `@PJL USTATUS JOB=ON`, `@PJL USTATUS DEVICE=ON`,
  `@PJL INFO STATUS`, `@PJL EOJ`.
- `StatusModel`: with PJL on a two-way link, `unsolicited: true`,
  `completion: Reported` (job end report → `JobDone`); without PJL, `None`.
- PJL job end means the job was processed, and on many models pages are still
  moving. Whether it may count as device completion must be decided per tested
  model; until tested, the profile says `None`.

## PostScript

The document is passed through (`PageData::Encoded`) inside a PJL envelope when
available. There is no rendering here: the input form is
`Document(PostScript)`, so only content that already is PostScript (or a later
converter) reaches it. PostScript is a programming language; documents from
untrusted sources are a risk to the printer and are not accepted without the
application's decision.

## Paper check

| Point | Result |
|---|---|
| Pass-through bytes through a stream dialect | `JobEncoder` reads `PageData::Encoded`; `page_specs` is empty |
| Job name needed in the preamble | `JobHeader::tag` |
| Completion for the job, not per page | `Verdict::JobDone` |
| Binary data containing the envelope escape | the encoder must reject or use PostScript binary protocols; rejecting is the default (`EncodeError::Source`) |

No further trait change.

## When built

Dependencies `printer-dialect`, `printer-model`, `print-raster`; capabilities
none. Properties: decode(encode(raster)) equals the raster (mutant: wrong byte
count in `ESC * b # W`); a job end report for another job name never completes
ours (mutant: ignores `NAME`). Fuzz the PJL reply parser (10,000 iterations,
4 KiB, 1 MiB); hostile unterminated replies. Fake: PJL responder on
`MemoryLink`. Proofs: none. Coverage 95%.
