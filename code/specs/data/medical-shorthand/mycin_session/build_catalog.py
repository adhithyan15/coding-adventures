"""Author the finding bindings explicitly; reuse the existing rendering grammar.

The aliases describe stated findings, not medical diagnostic rules. Likelihoods
and treatment facts come from the captured existing MYCIN libraries separately.
This application boundary writes a candidate catalog; importing it performs no IO.
"""
import json
from pathlib import Path


def build(base):
    concepts, bindings = [], {}

    def add(field, value, aliases, mode="categorical", negative=None):
        key = "obs_" + field + "_" + value
        concepts.append({"predicate": "mycin_observation", "value": key, "aliases": aliases})
        bindings[key] = {"field": field, "value": value, "mode": mode, "negative_value": negative}

    for field, label, short in (
        ("csf_gram_stain", "CSF Gram stain", "CSF GS"),
        ("csf_culture", "CSF culture", "CSF cx"),
        ("enteroviral_pcr", "enterovirus PCR", "EV PCR"),
    ):
        add(field, "positive", [label + " positive", short + " pos", short + "+"])
        add(field, "negative", [label + " negative", short + " neg", short + "-"])
    for field, noun, short, raised in (
        ("csf_glucose", "CSF glucose", "CSF gluc", "low"),
        ("csf_protein", "CSF protein", "CSF prot", "high"),
        ("csf_lactate", "CSF lactate", "CSF lact", "high"),
        ("serum_procalcitonin", "serum procalcitonin", "PCT", "high"),
        ("csf_neutrophilic_pleocytosis", "CSF neutrophilic pleocytosis", "CSF PMN pleocytosis", "high"),
        ("csf_lymphocytic_pleocytosis", "CSF lymphocytic pleocytosis", "CSF lymph pleocytosis", "high"),
    ):
        add(field, raised, [noun + " " + raised, raised + " " + noun, short + " " + raised])
        add(field, "normal", [noun + " normal", "normal " + noun, short + " nl"])
    for field, aliases in (
        ("fever", ["fever", "febrile"]), ("meningismus", ["stiff neck", "neck stiffness", "meningismus"]),
        ("seizure", ["seizure", "convulsion"]), ("immunocompromised", ["immunocompromised", "immunosuppressed"]),
        ("listeria_exposure", ["listeria exposure", "unpasteurized dairy exposure"]),
        ("recent_neurosurgery_or_shunt", ["recent neurosurgery", "CSF shunt"]),
        ("crowding_exposure", ["crowding exposure", "dormitory exposure"]),
        ("petechial_rash", ["petechial rash", "petechiae"]),
        ("neutropenia", ["neutropenia", "neutropenic"]),
        ("injection_drug_use", ["injection drug use", "IV drug use"]),
        ("prosthetic_material", ["prosthetic material", "prosthetic valve"]),
        ("healthcare_associated", ["healthcare associated", "hospital acquired"]),
    ):
        add(field, "present", aliases, "boolean", "absent")
    add("fever", "absent", ["afebrile", "fever absent"])
    add("immunocompromised", "absent", ["immunocompetent"])
    for value, aliases in (
        ("adult", ["adult"]), ("older_adult", ["older adult", "elderly"]),
        ("neonate", ["neonate", "newborn"]), ("infant_child", ["infant", "young child"]),
    ):
        add("age_band", value, aliases)
    for value, aliases in (
        ("gram_positive_diplococci", ["CSF gram-positive diplococci", "CSF GPC pairs"]),
        ("gram_negative_diplococci", ["CSF gram-negative diplococci", "CSF GNC pairs"]),
        ("gram_positive_bacilli", ["CSF gram-positive rods", "CSF GP bacilli"]),
        ("gram_negative_coccobacilli", ["CSF gram-negative coccobacilli"]),
        ("gram_negative_bacilli", ["CSF gram-negative rods", "CSF GN bacilli"]),
        ("gram_positive_cocci_clusters", ["CSF gram-positive cocci in clusters", "CSF GPC clusters"]),
        ("none_seen", ["CSF morphology none seen"]),
    ):
        add("csf_gram_morphology", value, aliases)
    for value, aliases in (
        ("urinary", ["urinary source", "UTI source"]),
        ("intravascular_line", ["central-line source", "intravascular line source"]),
        ("intraabdominal", ["intra-abdominal source", "abdominal source"]),
        ("skin_soft_tissue", ["skin source", "soft-tissue source"]),
        ("respiratory", ["respiratory source", "lung source"]),
        ("unknown", ["source unknown", "no clear source"]),
    ):
        add("infection_source", value, aliases)
    for field, aliases in (
        ("csf_gram_stain", ["CSF Gram stain", "CSF GS"]), ("csf_culture", ["CSF culture", "CSF cx"]),
        ("enteroviral_pcr", ["enterovirus PCR", "EV PCR"]), ("csf_glucose", ["CSF glucose", "CSF gluc"]),
        ("csf_protein", ["CSF protein", "CSF prot"]), ("csf_lactate", ["CSF lactate", "CSF lact"]),
        ("age_band", ["age band"]), ("infection_source", ["infection source"]),
    ):
        add(field, "requested", aliases, "request")
    add("csf_culture", "unavailable", ["CSF culture pending", "CSF cx pending"], "unavailable")
    result = {k: base[k] for k in ("version", "tier", "default_subject", "subjects", "times", "families")}
    result.update(author="Codex assistant; explicit MYCIN finding aliases and intended states",
                  authorization="User requested finishing MYCIN first and authorized synthetic inputs with intended interpretations.",
                  concepts=concepts, mycin_bindings=bindings)
    return result


if __name__ == "__main__":
    here = Path(__file__).parent
    base = json.loads((here.parent / "synthetic_reader/catalog.json").read_bytes())
    (here / "catalog.json").write_text(json.dumps(build(base), indent=2) + "\n")
