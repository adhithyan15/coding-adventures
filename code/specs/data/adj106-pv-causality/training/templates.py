"""templates.py -- the phrase bank for the fact-first template tier.

A template is a sentence with two kinds of markup:

* ``{slot}``      -- filled from the sampled case (``{drug}``, ``{n}``, ...);
* ``[[role|text]]`` -- the span that *is* a fact.  ``role`` is ``item`` for a Naranjo-item
  sentence (the predicate/value come from the table the template sits in) or one of the
  structural roles in ``ROLE_FACT`` below.

Item sentences never name the drug or the event: they say "the drug" / "the reaction".
That is a deliberate convention so that *every* occurrence of a drug or event name in a
generated text is a labelled mention (no unlabelled mentions to teach a model that
labels are optional).  See DATASET.md "limits".
"""

from __future__ import annotations

# role -> (predicate, value, attrs)
ROLE_FACT: dict[str, tuple[str, str | None, dict | None]] = {
    "drug": ("drug_mention", "suspect", None),
    "cdrug": ("drug_mention", "concomitant", None),
    "ae": ("ae_mention", None, None),
    "link": ("drug_ae_link", None, None),
    "nlink": ("drug_ae_link", None, None),  # negated link
    "age": ("subject_age", None, None),
    "sex": ("subject_sex", None, None),
    "dis": ("subject_disorder", None, {"role": "subject"}),
    "dose": ("dose", None, {"aspect": "amount"}),
    "freq": ("dose", None, {"aspect": "frequency"}),
    "route": ("route", None, None),
    "dur": ("duration", None, None),
    "onset": ("time_to_onset", None, None),
}

# ---------------------------------------------------------------------------
# Structural sentences (several spans each).  Slots: age, sexw (man/woman), dis, drug,
# cdrug, dose, freq, route, dur, ae, onset, linkp (link phrase), nlinkp.
# ---------------------------------------------------------------------------
DEMOGRAPHIC = [
    "A [[age|{age}-year-old]] [[sex|{sexw}]] with [[dis|{dis}]] presented to our clinic.",
    "We report a [[sex|{sexw}]] aged [[age|{age} years]] who has [[dis|{dis}]].",
    "[[age|{age}-year-old]] [[sex|{sexw}]] was admitted. {Pos} medical history included [[dis|{dis}]].",
    "The patient, a [[age|{age}-year-old]] [[sex|{sexw}]], had a background of [[dis|{dis}]].",
]
DEMOGRAPHIC_NO_DIS = [
    "A [[age|{age}-year-old]] [[sex|{sexw}]] presented to the emergency department.",
    "We describe a [[sex|{sexw}]] aged [[age|{age} years]] with no relevant history.",
]
EXPOSURE = [
    "The patient had been receiving [[drug|{drug}]] [[dose|{dose}]] [[route|{route}]] for [[dur|{dur}]].",
    "[[drug|{drug}]] [[dose|{dose}]], given [[route|{route}]], was started for this indication and continued for [[dur|{dur}]].",
    "Treatment with [[drug|{drug}]] was begun at [[dose|{dose}]] [[freq|{freq}]].",
    "{Pro} was prescribed [[drug|{drug}]] ([[dose|{dose}]], [[route|{route}]]).",
]
CONCOMITANT = [
    "Concomitant medication was [[cdrug|{cdrug}]].",
    "{Pro} was also taking [[cdrug|{cdrug}]] regularly.",
]
EVENT = [
    "After [[onset|{onset}]] of treatment the patient developed [[ae|{ae}]], [[link|{linkp}]] [[drug|{drug}]].",
    "The patient developed [[ae|{ae}]] [[onset|{onset}]] after the first dose; the clinicians [[link|{linkp}]] [[drug|{drug}]].",
    "[[ae|{ae}]] occurred after [[onset|{onset}]] of therapy and was [[link|{linkp}]] [[drug|{drug}]].",
]
EVENT_NO_ONSET = [
    "The patient developed [[ae|{ae}]], [[link|{linkp}]] [[drug|{drug}]].",
    "[[ae|{ae}]] was observed and was [[link|{linkp}]] [[drug|{drug}]].",
]
NEGATED_LINK = [
    "[[ae|{ae2}]] was [[nlink|{nlinkp}]] [[cdrug|{cdrug}]].",
]
LINK_PHRASES = ["attributed to", "considered secondary to", "thought to be induced by", "associated with"]
NEGATED_LINK_PHRASES = ["judged not related to", "not attributed to", "unrelated to"]

# ---------------------------------------------------------------------------
# Item sentences: (predicate, value) -> templates with exactly one [[item|...]] span.
# ---------------------------------------------------------------------------
ITEM: dict[tuple[str, str], list[str]] = {
    ("temporal_sequence", "compatible"): [
        "[[item|The reaction appeared after the drug was started.]]",
        "[[item|Onset followed the first dose of the drug by {n} days.]]",
        "[[item|The first signs came on {n} days after exposure began.]]",
        "[[item|Symptoms started only after the patient took the drug.]]",
        "[[item|The timing was compatible: the drug came first and the reaction followed.]]",
    ],
    ("temporal_sequence", "incompatible"): [
        "[[item|The reaction had been present for {n} weeks before the drug was started.]]",
        "[[item|Symptoms predated any exposure to the drug.]]",
        "[[item|The reaction began before the drug was ever given.]]",
        "[[item|Onset preceded the first dose by {n} days.]]",
    ],
    ("dechallenge", "positive"): [
        "[[item|The reaction resolved within {n} days of stopping the drug.]]",
        "[[item|After the drug was withdrawn the symptoms improved steadily.]]",
        "[[item|Discontinuation of the drug was followed by complete recovery.]]",
        "[[item|The reaction subsided once the drug was discontinued.]]",
        "[[item|Improvement began {n} days after the drug was stopped.]]",
    ],
    ("dechallenge", "negative"): [
        "[[item|The reaction persisted despite withdrawal of the drug.]]",
        "[[item|There was no improvement after the drug was stopped.]]",
        "[[item|Symptoms continued unchanged {n} weeks after the drug was discontinued.]]",
        "[[item|Stopping the drug did not alter the course of the reaction.]]",
    ],
    ("dechallenge", "not_done"): [
        "[[item|The drug was continued and was not withdrawn.]]",
        "[[item|The drug could not be stopped because it was essential, so no dechallenge was done.]]",
        "[[item|A dechallenge was not performed.]]",
        "[[item|The drug was maintained throughout the admission.]]",
    ],
    ("rechallenge", "positive"): [
        "[[item|The reaction recurred when the drug was restarted.]]",
        "[[item|On rechallenge with the drug the same symptoms returned within {n} days.]]",
        "[[item|Accidental re-exposure to the drug reproduced the reaction.]]",
        "[[item|The reaction reappeared after the drug was re-administered.]]",
    ],
    ("rechallenge", "negative"): [
        "[[item|The drug was re-introduced without any recurrence of the reaction.]]",
        "[[item|Rechallenge with the drug did not reproduce the symptoms.]]",
        "[[item|The drug was restarted and the patient remained free of the reaction.]]",
    ],
    ("rechallenge", "not_done"): [
        "[[item|Rechallenge was not attempted.]]",
        "[[item|The drug was not given again, for safety reasons.]]",
        "[[item|No re-exposure to the drug took place.]]",
    ],
    ("alternative_causes", "absent"): [
        "[[item|Extensive work-up excluded other causes of the reaction.]]",
        "[[item|No alternative explanation was found after {alt} was ruled out.]]",
        "[[item|There was no other plausible cause for the reaction.]]",
        "[[item|Other causes, including {alt}, were investigated and excluded.]]",
    ],
    ("alternative_causes", "present"): [
        "[[item|{alt} could also have explained the reaction.]]",
        "[[item|The reaction may equally have been caused by {alt}.]]",
        "[[item|An alternative cause, {alt}, could not be excluded.]]",
        "[[item|The patient also had {alt}, which could by itself produce this picture.]]",
    ],
    ("placebo_given", "reaction_recurred"): [
        "[[item|The reaction also occurred when a placebo was given.]]",
        "[[item|A placebo produced the same reaction.]]",
    ],
    ("placebo_given", "no_reaction"): [
        "[[item|No reaction occurred when a placebo was substituted.]]",
        "[[item|A single-blind placebo challenge did not provoke the reaction.]]",
    ],
    ("drug_level_toxic", "toxic"): [
        "[[item|The serum drug level was {lvl} the toxic range.]]",
        "[[item|A plasma concentration of the drug was found in the toxic range.]]",
        "[[item|The drug was detected at supratherapeutic levels in the blood.]]",
    ],
    ("drug_level_toxic", "not_toxic"): [
        "[[item|The serum drug level was within the therapeutic range.]]",
        "[[item|Plasma drug concentrations were not in the toxic range.]]",
    ],
    ("dose_response", "yes"): [
        "[[item|The reaction worsened when the dose was increased.]]",
        "[[item|The severity decreased after the dose was reduced.]]",
        "[[item|A dose-dependent pattern was evident.]]",
    ],
    ("dose_response", "no"): [
        "[[item|Changing the dose made no difference to the reaction.]]",
        "[[item|There was no dose-response relationship.]]",
    ],
    ("previous_similar_reaction", "yes"): [
        "[[item|The patient had a similar reaction to the same drug in the past.]]",
        "[[item|A previous exposure to a related drug had caused the same reaction.]]",
        "[[item|He reported an identical episode after an earlier course of this drug.]]",
    ],
    ("previous_similar_reaction", "no"): [
        "[[item|The patient had tolerated the drug in the past without any reaction.]]",
        "[[item|There was no history of a similar reaction to this or related drugs.]]",
    ],
    ("objective_evidence", "yes"): [
        "[[item|A biopsy confirmed the reaction.]]",
        "[[item|Laboratory tests objectively confirmed the reaction.]]",
        "[[item|The diagnosis was supported by characteristic imaging and histology findings.]]",
        "[[item|Objective evidence of the reaction was documented on examination.]]",
    ],
    ("objective_evidence", "no"): [
        "[[item|No objective test could confirm the reaction.]]",
        "[[item|The reaction was based on symptoms alone, without any confirmatory test.]]",
    ],
    ("prior_literature_reports", "yes"): [
        "[[item|This reaction to the drug has been described in previous reports.]]",
        "[[item|Several published reports have documented this reaction with the drug.]]",
        "[[item|The reaction is a well-recognised effect of the drug in the literature.]]",
    ],
    ("prior_literature_reports", "no"): [
        "[[item|To our knowledge, this reaction to the drug has not been reported before.]]",
        "[[item|A literature search found no previous reports of this reaction with the drug.]]",
    ],
}

# Sentences that talk about an item *without answering it* (no fact).  They contain the
# surface words of dechallenge/rechallenge/etc. but state no outcome; a model that fires on
# the keyword alone is wrong on these.  Unlabelled by design.
TRAPS = [
    "The drug was discontinued on day {n}.",
    "Therapy with the drug was reviewed at the weekly meeting.",
    "The dose of the drug was recorded in the chart.",
    "Blood was drawn for routine laboratory tests.",
    "The family was informed about the possible need to restart treatment.",
    "The patient was seen again in the clinic after {n} weeks.",
    "A placebo-controlled trial of a different intervention was mentioned in the discussion.",
    "Previous guidelines recommend monitoring during therapy.",
    "The ward round was attended by the pharmacy team.",
]

ALTERNATIVES = ["viral infection", "sepsis", "autoimmune disease", "underlying malignancy", "heart failure",
                "a concurrent infection", "hypothyroidism", "alcohol use", "renal impairment", "hepatitis B"]
DRUGS = ["amoxicillin", "carbamazepine", "lamotrigine", "vancomycin", "allopurinol", "amiodarone", "methotrexate",
         "isoniazid", "phenytoin", "ciprofloxacin", "metformin", "atorvastatin", "tacrolimus", "levetiracetam",
         "nivolumab", "linezolid", "valproate", "clozapine", "rifampicin", "lithium", "warfarin", "sulfasalazine"]
CDRUGS = ["paracetamol", "omeprazole", "furosemide", "aspirin", "salbutamol", "insulin glargine", "ramipril"]
EVENTS = ["a maculopapular rash", "acute hepatitis", "Stevens-Johnson syndrome", "thrombocytopenia", "agranulocytosis",
          "acute kidney injury", "pancreatitis", "interstitial pneumonitis", "bradycardia", "hyponatraemia",
          "peripheral neuropathy", "angioedema", "QT prolongation", "drug-induced lupus", "colitis"]
DISORDERS = ["type 2 diabetes", "epilepsy", "rheumatoid arthritis", "hypertension", "chronic kidney disease",
             "bipolar disorder", "atrial fibrillation", "tuberculosis", "gout", "asthma"]
DOSES = ["500 mg", "200 mg", "10 mg", "1 g", "75 mg", "40 mg", "5 mg/kg", "150 mg"]
FREQS = ["twice daily", "once daily", "every 8 hours", "three times a day"]
ROUTES = ["orally", "intravenously", "by intramuscular injection", "subcutaneously"]
DURS = ["3 weeks", "6 months", "10 days", "2 years", "5 days", "8 weeks"]
ONSETS = ["2 days", "1 week", "3 weeks", "36 hours", "10 days", "4 months"]
