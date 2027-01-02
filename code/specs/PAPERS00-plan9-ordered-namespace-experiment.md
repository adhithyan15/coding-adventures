# PAPERS00: Plan 9 ordered namespace lookup experiment

## Historical record and rights boundary

Rob Pike, Dave Presotto, Sean Dorward, Bob Flandrena, Ken Thompson, Howard
Trickey and Phil Winterbottom, *Plan 9 from Bell Labs*, *Computing Systems*
8(3), Summer 1995, pp. 221–254. Section 10, “Implementation of Name Spaces,”
pp. 238–239 (PDF sheet 18), describes ordered union-directory lookup. The USENIX-hosted
copy is identified by 2,048,548 bytes and SHA-256
`2b5552075f8b9368dd0a3110d3b12d7356aabd61a15f7bdc6ea209988318a29e`; its
reprint note records AT&T copyright and permission for that reprint. The
journal and alternate copies remain citation-only. No DOI is asserted for
this 1995 article.

The paper cites *The Use of Name Spaces in Plan 9*, presented at the 1992
SIGOPS European Workshop and reprinted in *Operating Systems Review* 27(2),
April 1993, pp. 72–76, DOI `10.1145/155848.155861`. Linux mount namespaces are
a separate modern comparison. The corpus stores publication metadata and
navigational locators only: no paper copy, OCR, excerpt or source-derived
byte anchor.

## Fixed offline comparison

Use two immutable synthetic directories, `L` and `R`, each a name-to-byte-value
map. View A searches `L,R`; view B searches `R,L`. Four names occur in every
turn in the same order: `shared`, `left-only`, `right-only`, `absent`.
`shared` has different values in L and R. `left-only` exists only in L;
`right-only` only in R; `absent` is in neither. Search stops at the first
matching directory. The literal expected rows are:

| View | Name | Value | Directory probes |
|---|---|---|---|
| A | shared | `L:shared` | L |
| A | left-only | `L:left-only` | L |
| A | right-only | `R:right-only` | L, R |
| A | absent | none | L, R |
| B | shared | `R:shared` | R |
| B | left-only | `L:left-only` | R, L |
| B | right-only | `R:right-only` | R |
| B | absent | none | R, L |

Each view therefore returns four literal value outcomes with six total
directory probes. Enumerate every ordered four-turn A/B schedule from fresh
state. There are 16 schedules and each has four names per turn: 256 outcomes
per policy and 384 directory probes per policy.

The serial baseline installs its active mapping on first use and each time a
turn changes views. The retained-view candidate installs an immutable mapping
at first use of each view and keeps that mapping for the remainder of the
schedule. Both use the same fixed directory order and lookup algorithm.
Report mapping installations separately from result outcomes and directory
probes. The serial policy has 40 installations over the 16 schedules; retained
views have 30. In mixed-view schedules, the candidate's peak is two resident
mappings versus the baseline's one, an extra retained mapping per such
schedule. A one-view schedule has one mapping under either policy.

ABAB is a positive named witness: serial installs four mappings, retained
views install two, saving two. AABB is a tie: both install two, while retained
views hold two mappings where the serial policy has one active mapping. The
positive witness supports the overbroad claim that retaining views always
reduces installs; the tie refutes that universal. Replay verdict and truth
over all 16 schedules remain distinct.

## Falsification controls

Run three explicit mutations against the same literal oracle:

1. On the first B turn of ABAB under the serial policy, keep A's mapping
   installed. The stale B lookup of `shared` selects source L and returns
   `L:shared`, instead of source R and `R:shared`. Record the source and probe
   sequence for every name; unique-name values may agree while probe order
   differs.
2. Reverse view B's order under the correct selected B mapping. Its shared
   name must report source L and `L:shared`, exposing the precedence error.
3. For B's `left-only` lookup, stop after R misses. This returns absent after
   probes `[R]` instead of the required `L:left-only` after `[R,L]`. Also pin
   the genuine absent B result with probes `[R,L]`, so the same absent value
   cannot hide a truncated search.

The test oracle is a literal per-view name/value/probe table. It checks each
result field independently and does not use the resolver's produced values to
form expectations. Controls preserve all other schedule inputs and identify
the first wrong view/name/turn.

## Reproducibility contract and limits

The implementation is an offline in-process mapping model; it does not open
or inspect a host filesystem, create namespaces, change isolation boundaries,
or exercise a kernel. It makes no security, mount, performance or deployed
Plan 9 claims. The report contains only synthetic names, values and modeled
probe/install records.

The generator writes one canonical report and one SHA-256-addressed snapshot.
The ADJ dictionary, rulebook and query are regenerated from exact report
bytes. The checker validates complete typed report evidence, both computations
and operand pins, snapshot equality and generated ADJ bytes without writing.
Fixed output paths use the shared no-follow atomic writer. The experiment also
checks a shifted report-byte pin, sensitive explain redaction and the existing
wrong-geometry replay regression.
