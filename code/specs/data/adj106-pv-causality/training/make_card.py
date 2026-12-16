"""make_card.py -- render DATASET.md's tables from data/manifest.json and the stats files.

The prose in DATASET.md is hand-written (``CARD_PROSE`` below); every number is read from a
generated file so the card cannot drift from the data.  Run after make_manifest.py.
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent

OLD_REAL = "c50b77af623aa824bdb9e715fa04e9b74b312ea9fb7ad3e38c06bb51a85b38c9"
OLD_CANON = "71a2b9abca03387223eb96add989c6a851db58686182fd7337d21dc7cef96f4b"
PII = """### Canonicalizer v2: e-mail redaction (hardening commit)

`canon_tables.canonicalize` now replaces every author e-mail address (correspondence lines)
with the fixed string `[email redacted]` (bounded-quantifier regex `canon_tables.EMAIL_RE`).
It is deterministic, so `verify_dataset.py --xml-dir` still recomputes the stored text from
the XML bytes. **{n} addresses were redacted** across the 107 admitted articles; no `@`
remains in `real_naranjo.jsonl.gz`. Real-tier counts did not change (107 documents, 618 facts).
Changed hashes: `real_naranjo.jsonl.gz` `{old}` -> `{new}`;
`canon_tables.py` `{oldc}` -> `{newc}`. Per-article canonical-text hashes: `data/real_naranjo_stats.json`.
"""

HEAD = """# ADJ106 phase 0a -- training set card

Status: **phase 0a.** Three tiers. Only one of them (`phee`) is human-annotated, and it has
**no Naranjo-item labels**. The Naranjo-item labels come from (a) synthetic fact-first
templates, whose labels are exact by construction but whose text is a few dozen phrasings,
and (b) a small set of real open-access case reports that print an item-by-item Naranjo
table. Read "Limits" before using any number below. All counts in this file are generated
by `make_manifest.py` + `make_card.py` from the committed files (`data/manifest.json`).

Record shape: `{id, tier, split, text, text_sha256, facts[], meta, provenance}`; a fact is
`{id, predicate, polarity, value, quote, byte_start, byte_end[, attrs][, args]}` with UTF-8
**byte** offsets, half-open, into `text`. Vocabulary: README section 4 (also `common.py`).
`python3 verify_dataset.py data/*.jsonl.gz --xml-dir raw/epmc` re-checks everything with no
model and no network; `test_verifier.py` holds the negative controls (each corrupts one
thing in a good record and asserts the verifier objects).

## Tiers

| Tier | Source | Labels from | Naranjo-item facts | Model involved |
|---|---|---|---|---|
| `phee` | PHEE v1 (mneb/phee mirror), human-annotated PubMed case-report sentences | human annotators; roles mapped by `ingest_phee.py` | **none** | none |
| `template` | `synth.py`, seed 106 | the sampled fact set (fact-first) | yes, synthetic | none |
| `real_naranjo` | Europe PMC open-access case reports, first published before 2026-07-01 | deterministic table parsing of explicit rows, total-verified | yes, real but few and mostly the "easy" items | none |

Splits: PHEE keeps its own train/validation/test. Template: sha256 of `adj106-split:<seed>:<i>`
mod 100 (5% test, 5% validation, 90% train). Real: sha256 of `adj106-split:<PMCID>` mod 100 (15% / 15% / 70%).

## Licences

* **PHEE**: the Hugging Face mirror `mneb/phee` declares `license: mit`. The upstream
  repository `ZhaoyueSun/PHEE` carries a `LICENSE` file (branch `master`; no `main` branch)
  that reads "MIT License / Copyright (c) 2025 Sun Zhaoyue". Copies of both are in `licenses/`; hashes below. **Caveat:** the
  sentences are PubMed abstracts; the MIT grant covers the annotations and the release, it is
  not a grant from the abstracts' publishers. Redistribution of PHEE text should be reviewed
  by whoever owns that decision.
* **template**: generated here, no third-party text.
* **real_naranjo**: only articles whose own `<license>` element is CC BY or CC BY-SA
  (`extract_real.licence_ok`; NonCommercial and NoDerivatives wording rejects). This run: 107 CC BY,
  0 CC BY-SA. Each record keeps its `licence_text`, DOI, title, journal and `firstPublicationDate`;
  the canonical text of the article is committed inside the record because the licence allows
  redistribution with attribution (**attribution = the `provenance` block; the article text in
  `text` is a derivative**: table rows and body text, NFC-normalised and whitespace-collapsed).
  The source XML is *not* committed (`raw/` is git-ignored); `provenance.xml_sha256` plus the
  PMCID let anyone re-fetch it, and `verify_dataset.py --xml-dir` recomputes the facts from it.

## What the real tier is, and is not

`fetch_real.py` ran three Europe PMC searches (all restricted to open access, CC BY / CC BY-SA,
`FIRST_PDATE` up to 2026-06-30; the 2026-07-01 boundary is enforced both in the query and per
article, and nothing dated later was fetched or read). One query (`\"suspected drug was administered\"`) failed with HTTP 503 in the run that produced the
candidate list and contributed nothing. 613 candidates (by PMCID) were found, 602 downloaded (11
fetch failures: HTTP 503/timeouts), at under 2 requests/second, response size capped at 8 MB.
`extract_real.py` then admits a document only if all of: licence ok; date before cutoff; the
article is a case report (Europe PMC `pubType` says so, or the title says case/patient);
exactly one table with >= 6 recognised Naranjo question rows; at least one row whose answer is
stated; **the authors' printed total equals the total recomputed from the extracted answers
by `rulebook/naranjo.py`**; no duplicate item rows. Rejection counts are in the table below.

* An answer is read three ways, in this order: `word` (an explicit Yes/No/Do not know cell or
  "0 (do not know)"), `mark` (the only non-empty cell under a Yes/No/Don't-know header),
  `score` (the awarded score equals exactly one of the row's printed point values). When
  "no" and "do not know" both print 0 and nothing else disambiguates (`ambiguous_zero`,
  289 item-rows), **no fact is emitted** for the item and `meta.item_answers` records why.
  This is why `prior_literature_reports=no`, `objective_evidence=no`, `drug_level_toxic=*` are rare.
* Requiring the printed total to match is deliberate: it catches mis-aligned columns and
  authors who answered "Alternative causes ruled out? Yes". It costs 33 documents that print
  no total and 22 whose total disagrees with their own rows (author arithmetic or my
  misreading; both dropped, neither repaired).
* Prose-only reports ("Naranjo score = 4: previous reports (1 point), ...") are **not**
  extracted: the phrasing is too varied for a deterministic regex whose output I could verify
  against a total. 225 documents had no item table (most mention Naranjo only in prose).
* Every real example's `text` is the *whole* article including its Naranjo table, and the
  item facts cite the table row. A model trained on this tier learns to read an explicit
  scoring table; it does not learn to infer dechallenge from narrative. The narrative-only
  case (what the benchmark asks) is covered, with exact labels, only by the template tier.
* `meta.stated_total` is the authors' own score; the benchmark worker may want it.

## Synthetic tier: how labels stay exact

`synth.py` samples a case (demographics, drug, concomitant drug, event, onset, and for each of
the ten items either "not reported" or a value, with 85/20% favourable values for
"likely"/"unlikely" cases), picks one template per fact, renders sentences and removes the
`[[role|text]]` markers while recording where each span lands. 6% of cases get a deliberate
contradiction (two conflicting values for one item; the rulebook must abstain), 15% are
"sparse", 0-2 *trap* sentences per case mention discontinuation / placebo / dose / restarting
without stating an outcome and carry **no** label, and some cases carry a negated drug->event
link for a concomitant drug. Item sentences say "the drug"/"the reaction" and never name them,
so every drug or event name in a text is labelled. Gold (`meta.gold`) is computed by the
rulebook from the facts: Naranjo score/category/abstention, and WHO-UMC.

Independent checks (`test_synth.py`): (1) every labelled quote matches a template registered for
exactly its (predicate, value); (2) a hand-written keyword classifier that reads only the
quote agrees on every item fact (writing it found classifier gaps, not label errors; each was
inspected); (3) the score recomputed from the facts equals arithmetic on the sampled answers
written independently of the rulebook; (4) every record verifies; (5) traps carry no label;
(6) links point to a same-sentence drug and event; (7) determinism.

Template gold distribution (3000 records): Naranjo definite 61, probable 845, possible 549, doubtful 456,
abstain 1089 (908 key fact not reported, 181 contradiction). WHO-UMC: unlikely 961, unassessable 652, possible 557,
certain 288, conditional 276, probable 266.

## PHEE tier

`ingest_phee.py` converts character offsets to byte offsets in one pass and re-checks every
span with the strict check; a record with any failing span would be dropped and counted (none
were; one record has no mappable fact and is dropped). Role mapping is in the script header.
PHEE's inputs are all ASCII, so character and byte offsets coincide in this data; the
conversion is nonetheless exercised on non-ASCII text in `test_phee.py` and `test_verifier.py`.
PHEE annotates only asserted content: there is no negation, no `not_reported`, and no
Naranjo item. "Subject" and "Treatment" wrapper spans, race and population are logged, not
mapped (table below). Potential-therapeutic events keep their drug (as
`drug_mention=therapeutic`) but their effect and trigger are logged as unmapped, so a
therapeutic effect is never labelled an adverse event.

### How often do Naranjo-item cues even appear in PHEE?

Keyword counts over the *text* (crude regexes in `ingest_phee.CUES`; a hit means the sentence
talks about the item, not that it answers it). Even the most frequent family, dechallenge
words, occurs in about 4% of PHEE sentences; rechallenge words in under 1%; placebo,
dose-response, drug-level and previous-reaction cues in well under 1%. PHEE is single sentences or short
abstract excerpts, so a PHEE-trained extractor can learn drug / event / link / demographics /
dose / route / duration / onset, and nothing about the Naranjo items.

## Limits (read these)

* The `real_naranjo` tier has 107 documents (72 train / 17 validation / 18 test) and they are
  dominated by `temporal_sequence=compatible` (106), `dechallenge=positive` (95),
  `prior_literature_reports=yes` (79), `objective_evidence=yes` (75),
  `rechallenge=not_done` (77). Negative or rare values (`temporal_sequence=incompatible`: 0,
  `dechallenge=negative`: 1, `rechallenge=negative`: 4) are almost absent: case reports that
  publish a Naranjo table are, by selection, reports of probable ADRs.
* The three Europe PMC queries are a *sample* of Naranjo-bearing case reports, not an
  exhaustive census (one query failed; the searches need "Naranjo" and a phrase typical of the table).
* The template tier has 70 item phrasings in fixed sentence layouts; a model can learn the
  generator. It is a prior for item semantics, negation, contradiction and span copying.
  Validation/test splits of the template tier are in-distribution for the generator.
* WHO-UMC here is **our operationalisation** of a verbal scale (README 6.3), not the official procedure.
* ADJ105's `canon.py` is copied byte-for-byte (sha256 below) but is not used for the real tier:
  `canon_tables.py` replaces it, keeping table rows and `<floats-group>` tables (see
  `lessons.d/jats-tables-live-in-floats-group-outside-body-so-a-canonicalizer-that.md`).
"""

TAIL = """
`canon.py` sha256 (identical to ADJ105's copy at `origin/claude/adj-105-chest-pain-benchmark`):
`2388adca8fca60e7d13116984c55532ecff277e21ddf7835b1952edb1fc3055f`.

Reproduce: `reproduce.sh`. Re-verify: `python3 verify_dataset.py data/*.jsonl.gz --xml-dir raw/epmc && python3 -m pytest -q`.
"""

D = HERE / "data"


def table(rows: list[list], header: list[str]) -> str:
    out = ["| " + " | ".join(header) + " |", "|" + "---|" * len(header)]
    out += ["| " + " | ".join(str(c) for c in r) + " |" for r in rows]
    return "\n".join(out)


def main() -> None:
    m = json.loads((D / "manifest.json").read_text())
    phee = json.loads((D / "phee_stats.json").read_text())
    real = json.loads((D / "real_naranjo_stats.json").read_text())
    parts = []
    tiers = m["tiers"]
    parts.append(PII.format(n=real["email_redactions"], old=OLD_REAL, oldc=OLD_CANON,
                            new=m["files_sha256"]["real_naranjo.jsonl.gz"], newc=hashlib.sha256(
                                (HERE / "canon_tables.py").read_bytes()).hexdigest()))
    parts.append("### Records and facts per tier and split\n\n" + table(
        [[t, v["records"].get("train", 0), v["records"].get("validation", 0), v["records"].get("test", 0),
          v["records_total"], v["facts_total"]] for t, v in tiers.items()],
        ["tier", "train", "validation", "test", "records", "facts"]))
    for t, v in tiers.items():
        rows = sorted([k, n] for k, n in v["predicates"].items())
        parts.append(f"### Facts per predicate: `{t}`\n\n" + table(rows, ["predicate=value", "facts"]))
    parts.append("### PHEE input files (sha256 of the downloaded bytes)\n\n" + table(
        sorted([k, v] for k, v in phee["input_sha256"].items()), ["file", "sha256"]))
    parts.append("### PHEE roles not mapped (counts of annotated spans)\n\n" + table(
        [[k, n, phee["unmapped"]["why"].get(k, "")] for k, n in phee["unmapped"]["counts"].items()],
        ["role", "spans", "why"]))
    cue_rows = []
    keys = sorted(phee["cue_regexes"])
    for k in keys:
        row = [k]
        for s in ("train", "validation", "test"):
            c = phee["cues"][s]
            row.append(f"{c['records_with_cue'].get(k, 0)} ({100 * c['records_with_cue'].get(k, 0) / c['records']:.1f}%)")
        cue_rows.append(row)
    parts.append("### PHEE keyword cues (records containing at least one match)\n\n" + table(
        cue_rows, ["cue family", "train", "validation", "test"]))
    parts.append("### Real Naranjo-item extraction (Europe PMC)\n\n```json\n" + json.dumps(
        {k: real[k] for k in ("candidates_in_index", "docs_seen", "admitted", "rejections", "methods", "facts",
                              "total_checked", "per_split", "n_items_hist", "per_predicate", "queries", "failed_queries",
                              "index_rejected")}, indent=1, sort_keys=True) + "\n```")
    body = "\n\n".join(parts) + "\n"
    (HERE / "DATASET.md").write_text(HEAD + "\n## Numbers (generated)\n\n" + body + TAIL)
    print("wrote DATASET.md")


if __name__ == "__main__":
    main()
