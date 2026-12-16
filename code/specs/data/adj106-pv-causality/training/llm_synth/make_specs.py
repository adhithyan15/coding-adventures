"""make_specs.py -- write fact-set specs for the llm_synth tier (no model, no network).

    python3 make_specs.py --n 2000 --seed 106 --out specs.jsonl --batches batches --batch-size 100

*Fact-first*: this script decides every fact -- drug, event, patient, dose, and the value of each
of the ten Naranjo items (or ``not_reported``) -- *before* any prose exists.  The gold Naranjo
category and abstention come from ``rulebook/naranjo.py`` run on exactly those facts.  A renderer
(a LOCAL open-weights model, Qwen3-8B or Phi-4-mini, see ``llm.py`` and ``prompt.md``) only turns the facts into
prose; it never decides a label.  Every name in a fact (drug, event, indication, dose, route, onset, duration,
concomitant drug, alternative cause) is a *mined* string (``pairs.py`` reads the phrase bank); this file contains
instructions for the renderer (``SAY``, ``SILENT_ON``), which are prompts, not training text.

Determinism: spec ``i`` is drawn from ``random.Random(f"{seed}:{i}")`` and carries
``spec_sha256`` = sha256 of its canonical JSON (without that field).  Same seed, same bytes.

Balance (the real tier is skewed to positive values; this tier is not):

* the target bucket -- definite, probable, possible, doubtful, abstain -- is assigned by a seeded
  shuffle inside each block of five, so each bucket gets exactly 20% (of the abstentions, 85%
  are ``key_fact_not_reported`` and 15% are ``no_subject``: the report itself says the event was
  unrelated to the drug);
* items are then sampled with a bucket-dependent lean, and ~65% of specs additionally *force* one
  (sometimes two) rare values -- temporal incompatible, dechallenge negative, rechallenge
  positive / negative, alternative causes present, placebo, toxic drug level, dose-response,
  previous similar reaction -- before the rulebook confirms the bucket (rejection sampling);
* clinical coherence rules: a re-challenge needs a positive dechallenge before it (the drug was
  stopped), a drug that was never stopped cannot have been re-challenged.

``contradiction`` abstentions are not generated: two facts that disagree about one item cannot be
rendered as coherent prose and are covered by the template tier.
"""

from __future__ import annotations

import argparse
import random
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parent.parent / "rulebook"))

import naranjo  # noqa: E402
import pairs as P  # noqa: E402
from common import dumps, sha256_hex  # noqa: E402

BUCKETS = ["definite", "probable", "possible", "doubtful", "abstain"]
ITEM_ORDER = ["temporal_sequence", "dechallenge", "rechallenge", "alternative_causes", "placebo_given", "drug_level_toxic",
              "dose_response", "previous_similar_reaction", "objective_evidence", "prior_literature_reports"]
VALUES = {pred: list(vmap) for _, pred, vmap in naranjo.ITEMS}
FAV = {"temporal_sequence": "compatible", "dechallenge": "positive", "rechallenge": "positive", "alternative_causes": "absent",
       "placebo_given": "no_reaction", "drug_level_toxic": "toxic", "dose_response": "yes", "previous_similar_reaction": "yes",
       "objective_evidence": "yes", "prior_literature_reports": "yes"}
OTHERS = {p: [v for v in VALUES[p] if v != FAV[p]] for p in FAV}
P_REPORTED = {"dechallenge": 0.75, "rechallenge": 0.35, "placebo_given": 0.12, "drug_level_toxic": 0.25, "dose_response": 0.30,
              "previous_similar_reaction": 0.35, "objective_evidence": 0.55, "prior_literature_reports": 0.45}
LEAN = {"definite": 0.90, "probable": 0.72, "possible": 0.42, "doubtful": 0.12, "abstain": 0.5}
RARE = [("temporal_sequence", "incompatible"), ("dechallenge", "negative"), ("rechallenge", "positive"),
        ("rechallenge", "negative"), ("alternative_causes", "present"), ("placebo_given", "reaction_recurred"),
        ("placebo_given", "no_reaction"), ("drug_level_toxic", "toxic"), ("dose_response", "yes"),
        ("previous_similar_reaction", "yes")]

#: what each (predicate, value) *means*, in plain words, for the renderer.  Never mentions a scale.
SAY = {
    ("temporal_sequence", "compatible"): "The reaction began after the patient started the suspect drug (the drug came first).",
    ("temporal_sequence", "incompatible"): "The same reaction was already present before the patient ever took the suspect drug (the drug came second).",
    ("dechallenge", "positive"): "The suspect drug was stopped (or withheld) and the reaction then improved or resolved.",
    ("dechallenge", "negative"): "The suspect drug was stopped but the reaction did NOT improve.",
    ("dechallenge", "not_done"): "The suspect drug was NOT stopped; it was continued, so nothing is known about stopping it.",
    ("rechallenge", "positive"): "The suspect drug was given again later and the same reaction came back.",
    ("rechallenge", "negative"): "The suspect drug was given again later and the reaction did NOT come back.",
    ("rechallenge", "not_done"): "The suspect drug was deliberately not given again.",
    ("alternative_causes", "present"): "Another plausible cause for the reaction was identified: {alt}.",
    ("alternative_causes", "absent"): "Other plausible causes were looked for ({excluded}) and none was found.",
    ("placebo_given", "reaction_recurred"): "A placebo was given and the same reaction occurred.",
    ("placebo_given", "no_reaction"): "A placebo was given and the reaction did NOT occur.",
    ("drug_level_toxic", "toxic"): "A measured blood or serum level of the suspect drug was in the toxic range (above the therapeutic range).",
    ("drug_level_toxic", "not_toxic"): "A measured level of the suspect drug was within the therapeutic range, not toxic.",
    ("dose_response", "yes"): "The reaction became more severe with a higher dose, or less severe with a lower dose.",
    ("dose_response", "no"): "Changing the dose made no difference to the reaction.",
    ("previous_similar_reaction", "yes"): "On an earlier occasion the patient had had a similar reaction to this or a closely related drug.",
    ("previous_similar_reaction", "no"): "The patient had taken this or a related drug before without any such reaction.",
    ("objective_evidence", "yes"): "The reaction was confirmed by an objective finding (a test result, biopsy, imaging or examination finding).",
    ("objective_evidence", "no"): "No objective test or finding confirmed the reaction; it rested on symptoms and history alone.",
    ("prior_literature_reports", "yes"): "The reaction is already described in the medical literature for this drug.",
    ("prior_literature_reports", "no"): "The authors found no earlier published report of this reaction with this drug.",
}
#: what ``not_reported`` forbids, in plain words
SILENT_ON = {
    "temporal_sequence": "when the reaction began relative to starting the drug (no onset timing, no 'after/before starting')",
    "dechallenge": "whether the drug was stopped and what happened afterwards (no stopping, no recovery, no persistence)",
    "rechallenge": "whether the drug was ever given again (no restart, no recurrence, no re-exposure)",
    "alternative_causes": "whether other causes were considered, excluded, or found (no work-up, no differential)",
    "placebo_given": "any placebo or sham challenge",
    "drug_level_toxic": "any measured drug level or concentration",
    "dose_response": "any effect of changing the dose (no dose increase or reduction, no titration)",
    "previous_similar_reaction": "any earlier reaction, earlier exposure, allergy history or tolerance of the drug",
    "objective_evidence": "any test, biopsy, imaging, examination or laboratory finding about the reaction",
    "prior_literature_reports": "whether the reaction is described in the literature or is a known effect of the drug",
}
SAY_STRUCTURAL = {
    ("drug_mention", "suspect"): "Name the suspect drug exactly: {must}.",
    ("drug_mention", "concomitant"): "Mention the concomitant drug exactly: {must}. It is unrelated to the event.",
    ("drug_ae_link", "present"): ("State that the treating clinicians attributed the event to the suspect drug (use a phrase such as "
                                  "'attributed to', 'induced by' or 'secondary to'; do not hedge with category words)."),
    ("drug_ae_link", "negated"): ("State that the treating clinicians judged the event NOT related to the suspect drug "
                                  "(for example 'not attributed to' or 'unrelated to')."),
}
SAY_PLAIN = {
    "ae_mention": "Name the adverse event exactly: {must}.",
    "subject_age": "State the patient's age as digits: {must}.",
    "subject_sex": "State the patient's sex with an ordinary word ({sex_word}).",
    "subject_disorder": "State the indication the drug was prescribed for, exactly: {must}.",
    "route": "State the route of administration exactly: {must}.",
    "time_to_onset": "State the time from first dose to onset of the event, exactly: {must}.",
    "duration": "State how long the patient had been taking the drug when the event was recognised, exactly: {must}.",
}
SECTION_STYLES = ["plain_paragraphs", "headed_sections", "telegraphic_clinical_note", "bulleted_summary", "journal_case_report",
                  "discharge_summary"]
VOICES = ["first_person_plural", "third_person_past", "impersonal_passive"]
DISTRACTOR_KINDS = ["vitals_on_arrival", "household_and_diet", "weather_or_travel"]  # instructions to the renderer, not text


def gold_of(items: dict[str, str], link_polarity: str) -> dict:
    """Run the rulebook on the facts these answers realise (subject facts + one fact per reported item)."""
    facts = [{"predicate": "drug_mention", "polarity": "present", "value": "suspect"},
             {"predicate": "ae_mention", "polarity": "present", "value": None},
             {"predicate": "drug_ae_link", "polarity": link_polarity, "value": None}]
    facts += [{"predicate": p, "polarity": "present", "value": v} for p, v in items.items() if v != "not_reported"]
    return {"naranjo": naranjo.assess_naranjo(facts), "who_umc": naranjo.assess_who_umc(facts)}


def coerce(items: dict[str, str], forced: set[str]) -> None:
    """Clinical coherence.  Forced items win over unforced ones."""
    rc, dc = items["rechallenge"], items["dechallenge"]
    if rc in ("positive", "negative") and dc != "positive":
        if "dechallenge" in forced and "rechallenge" not in forced:
            items["rechallenge"] = "not_reported"
        else:
            items["dechallenge"] = "positive"
    elif dc == "not_done" and rc in ("positive", "negative"):
        items["rechallenge"] = "not_reported"


def sample_items(rng: random.Random, bucket: str, abstain_kind: str | None) -> dict[str, str]:
    lean = LEAN[bucket]
    forced: dict[str, str] = {}
    if rng.random() < 0.65:
        for p, v in rng.sample(RARE, 1 if rng.random() < 0.7 else 2):
            forced[p] = v
    items: dict[str, str] = {}
    for p in ITEM_ORDER:
        rep = 1.0 if p in ("temporal_sequence", "alternative_causes") else P_REPORTED[p]
        if p in forced:
            items[p] = forced[p]
        elif p == "temporal_sequence":
            # "incompatible" is rare in life and cannot appear in a definite/probable case; keep it a minority outside doubtful
            items[p] = "incompatible" if rng.random() < (0.35 if bucket == "doubtful" else 0.06) else "compatible"
        elif rng.random() < rep:
            items[p] = FAV[p] if rng.random() < lean else rng.choice(OTHERS[p])
        else:
            items[p] = "not_reported"
    if abstain_kind == "key_fact_not_reported":
        drop = rng.choice([("temporal_sequence",), ("alternative_causes",), ("temporal_sequence", "alternative_causes")])
        for p in drop:
            items[p] = "not_reported"
    coerce(items, set(forced))
    return items


def bucket_ok(items: dict[str, str], link_polarity: str, bucket: str, abstain_kind: str | None) -> bool:
    g = gold_of(items, link_polarity)["naranjo"]
    if bucket == "abstain":
        return g["abstain"] == abstain_kind
    return g["abstain"] is None and g["category"] == bucket


def build_spec(seed: int, i: int) -> dict:
    rng = random.Random(f"{seed}:{i}")
    block = list(BUCKETS)
    random.Random(f"{seed}:bucket:{i // 5}").shuffle(block)
    bucket = block[i % 5]
    abstain_kind = None
    if bucket == "abstain":
        abstain_kind = "no_subject" if rng.random() < 0.15 else "key_fact_not_reported"
    link_polarity = "negated" if abstain_kind == "no_subject" else "present"
    for _ in range(2000):
        items = sample_items(rng, bucket, abstain_kind)
        if bucket_ok(items, link_polarity, bucket, abstain_kind):
            break
    else:  # pragma: no cover - would mean the sampler cannot reach a bucket at all
        raise RuntimeError(f"spec {i}: could not reach bucket {bucket}")

    pair = rng.choice(P.PAIRS)
    details = P.draw_details(rng, pair)
    age = rng.randint(18, 92)
    sex = rng.choice(["female", "male"])
    n_items = sum(v != "not_reported" for v in items.values())
    short = n_items <= 5 and rng.random() < 0.45
    full = not short
    temporal = items["temporal_sequence"]
    onset, duration, freq = details["onset"], details["duration"], details["frequency"]
    conc_pool = [c for c in P.CONCOMITANT if c.lower() != pair["drug"].lower()]
    concomitant = rng.sample(conc_pool, rng.choice([0, 1, 2, 3] if full else [0, 0, 1]))
    include = lambda p_full, p_short: rng.random() < (p_full if full else p_short)  # noqa: E731
    timing_ok = temporal == "compatible"  # onset / duration are only stated when the drug demonstrably came first

    facts: list[dict] = []

    def add(predicate: str, value, polarity: str = "present", attrs=None, must=None, args=None) -> str:
        fid = f"f{len(facts)}"
        f = {"id": fid, "predicate": predicate, "polarity": polarity, "value": value}
        if attrs:
            f["attrs"] = attrs
        if must is not None:
            f["must_contain"] = must
        if args:
            f["args"] = args
        facts.append(f)
        return fid

    d_id = add("drug_mention", "suspect", must=pair["drug"])
    e_id = add("ae_mention", None, must=pair["ae"])
    add("drug_ae_link", None, polarity=link_polarity, args={"drugs": [d_id], "events": [e_id]})
    for c in concomitant:
        add("drug_mention", "concomitant", must=c)
    if include(0.95, 0.9):
        add("subject_age", None, must=str(age))
    if include(0.95, 0.9):
        add("subject_sex", None)
    if include(0.8, 0.3):
        add("subject_disorder", None, attrs={"role": "indication"}, must=details["indication"])
    if include(0.9, 0.5):
        add("dose", None, attrs={"aspect": "amount"}, must=details["dose"])
    if include(0.5, 0.1):
        add("dose", None, attrs={"aspect": "frequency"}, must=freq)
    if include(0.8, 0.3):
        add("route", None, must=details["route"])
    if timing_ok and include(0.85, 0.5):
        add("time_to_onset", None, must=onset)
    if timing_ok and include(0.6, 0.15):
        add("duration", None, must=duration)

    alt = rng.choice(P.ALT_CAUSES)
    excluded = ", ".join(rng.sample([a for a in P.ALT_CAUSES if a != alt], 2))  # mined disorder names (pairs.py)
    for p in ITEM_ORDER:
        if items[p] != "not_reported":
            add(p, items[p])
    not_reported = [p for p in ITEM_ORDER if items[p] == "not_reported"]
    # distractors never touch an item: no laboratory results, no allergy or alcohol history
    kinds = rng.sample(DISTRACTOR_KINDS, rng.choice([0, 1, 2] if full else [0, 1]))
    style = {
        "length": "case_report" if full else "short_note",
        "words": [150, 400] if full else [45, 110],
        "section_style": rng.choice(SECTION_STYLES) if full else rng.choice(["plain_paragraphs", "telegraphic_clinical_note"]),
        "voice": rng.choice(VOICES),
        "distractors": kinds,
    }
    gold = gold_of(items, link_polarity)
    spec = {
        "spec_id": f"ls-{seed}-{i:05d}", "seed": seed, "index": i,
        "bucket": bucket if abstain_kind is None else f"abstain:{abstain_kind}",
        "patient": {"age": age, "sex": sex},
        "naranjo_items": items,
        "not_reported": not_reported,
        "details": {"alternative_cause": alt, "excluded_causes": excluded},
        "facts": facts,
        "style": style,
        "gold": {"naranjo": {k: gold["naranjo"][k] for k in ("score", "category", "abstain", "category_if_forced")},
                 "who_umc": gold["who_umc"]["category"]},
    }
    spec["spec_sha256"] = spec_hash(spec)
    return spec


def spec_hash(spec: dict) -> str:
    return sha256_hex(dumps({k: v for k, v in spec.items() if k != "spec_sha256"}).encode("utf-8"))


def say_for(f: dict, spec: dict) -> str:
    """The plain-language instruction for one fact.  Derived from the stored fact, never stored."""
    p, v, must = f["predicate"], f["value"], f.get("must_contain")
    sex = spec["patient"]["sex"]
    if p in ("drug_mention", "drug_ae_link"):
        return SAY_STRUCTURAL[(p, v if p == "drug_mention" else f["polarity"] if p == "drug_ae_link" else None)].format(
            must=must, sex_word="man/male" if sex == "male" else "woman/female")
    if p == "dose":
        return (f"State the dose exactly: {must}." if f["attrs"]["aspect"] == "amount"
                else f"State the dose frequency exactly: {must}.")
    if p in SAY_PLAIN:
        return SAY_PLAIN[p].format(must=must, sex_word="man/male" if sex == "male" else "woman/female")
    d = spec["details"]
    return SAY[(p, v)].format(alt=d["alternative_cause"], excluded=d["excluded_causes"])


def render_view(spec: dict) -> dict:
    """What the renderer sees: no gold, no bucket, no score, nothing that reads as a scale."""
    return {
        "spec_id": spec["spec_id"],
        "spec_sha256": spec["spec_sha256"],
        "facts": [{"fact_id": f["id"], "say": say_for(f, spec), **({"must_contain": f["must_contain"]} if "must_contain" in f else {})}
                  for f in spec["facts"]],
        "do_not_mention": [SILENT_ON[p] for p in spec["not_reported"]],
        "style": spec["style"],
    }


def build(n: int, seed: int) -> list[dict]:
    return [build_spec(seed, i) for i in range(n)]


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--n", type=int, default=2000)
    ap.add_argument("--seed", type=int, default=106)
    ap.add_argument("--out", required=True)
    ap.add_argument("--batches", help="directory for batch_XX.jsonl renderer views")
    ap.add_argument("--batch-size", type=int, default=100)
    a = ap.parse_args()
    specs = build(a.n, a.seed)
    Path(a.out).write_text("".join(dumps(s) + "\n" for s in specs), encoding="utf-8")
    print(len(specs), "specs ->", a.out)
    if a.batches:
        d = Path(a.batches)
        d.mkdir(parents=True, exist_ok=True)
        for k in range(0, len(specs), a.batch_size):
            chunk = specs[k:k + a.batch_size]
            (d / f"batch_{k // a.batch_size:02d}.jsonl").write_text("".join(dumps(render_view(s)) + "\n" for s in chunk), encoding="utf-8")
        print(f"{-(-len(specs) // a.batch_size)} batch files ->", a.batches)


if __name__ == "__main__":
    main()
