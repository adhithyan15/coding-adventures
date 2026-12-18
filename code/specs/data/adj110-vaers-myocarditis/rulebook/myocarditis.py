"""myocarditis.py -- the Python reference rulebook (README 6.2, 6.4a).

It grades one report's verified graph against the CDC case definitions (MMWR 2021;70(27),
Table 1) for acute myocarditis and pericarditis. ``myocarditis.adj`` is the second,
independent implementation. ``equivalence.py`` requires the two to agree on outputs and
on support.

Inputs (README 6.4a)
--------------------
The facts Adj-Lang sees, in the same lowered spelling:

* ``nodes``: id -> (type, polarity, modality), for example
  ``("troponin_test", "affirmed", "present")``;
* ``edges``: (edge id, rel, from, to), with rel lowered (``result_of``, ``about_subject``);
* ``age_band``: ``under_12``, ``twelve_plus`` or ``unknown`` (from ``AGE_YRS``);
* ``cmps``: ``(Q, L, R)`` from ``compare.py``, with R in ``gt``, ``eq``, ``lt``.

Output
------
``{"myocarditis": ..., "pericarditis": ..., "myopericarditis": bool,
"upgrade_blocked": set, "support": set of (fact, id)}``

The myocarditis output is one of ``confirmed``, ``probable``, ``subclinical_confirmed``,
``subclinical_probable``, ``not_a_case``, or ``insufficient:<reason>``.

``support`` is the derivation in comparable form. Each derived fact that holds is paired
with the id of every mention, value or limit that made it hold. The reader turns those
ids back into byte spans (``pgraph/lower.py`` ``cite``).
"""

from __future__ import annotations

import schema as S

ECG_MYO = {"st_elevation", "st_t_abnormality", "arrhythmia", "conduction_delay"}
ECHO_ABN = {"reduced_function", "wall_motion_abnormality"}
PERI_CHEST = {"chest_pain", "chest_pressure", "pleuritic_pain"}
PERI_ECG = {"st_elevation", "pr_depression"}
CASES = {"confirmed", "probable", "subclinical_confirmed", "subclinical_probable"}


def grade(nodes: dict[str, tuple[str, str, str]], edges: list[tuple[str, str, str, str]], age_band: str,
          cmps: list[tuple[str, str, str]]) -> dict:
    other = {i for i, (t, _, _) in nodes.items() if t == "other_person"}
    other_subject = {src for _, rel, src, dst in edges if rel == "about_subject" and dst in other}

    def counts(i: str) -> bool:
        t, p, m = nodes[i]
        return p == "affirmed" and m == "present" and i not in other_subject

    counting = {i for i in nodes if counts(i)}

    def of_type(types) -> set[str]:
        return {i for i in counting if nodes[i][0] in types}

    sup: set[tuple[str, str]] = set()

    def note(name: str, ids) -> bool:
        ids = set(ids)
        sup.update((name, i) for i in ids)
        return bool(ids)

    # Symptoms: the adult list, or for children under 12, two different nonspecific ones.
    symptomatic = note("symptom", of_type(S.SYMPTOMS))
    child = of_type(S.CHILD_SYMPTOMS)
    if age_band == "under_12" and len({nodes[i][0] for i in child}) >= 2:
        symptomatic = note("child_symptom", child) or symptomatic

    # Troponin above the upper limit of normal: a stated limit beaten by the solver-side
    # comparison, or the narrative's own "elevated" qualifying the test.
    tests = of_type({"troponin_test"})
    result_of = {(src, dst) for _, rel, src, dst in edges if rel == "result_of"}
    limit_of = {(src, dst) for _, rel, src, dst in edges if rel == "limit_of"}
    qualifies = {(src, dst) for _, rel, src, dst in edges if rel == "qualifies"}
    gt = {(q, lim) for q, lim, r in cmps if r == "gt"}
    trop_above = False
    for t in tests:
        for q, tt in result_of:
            if tt != t:
                continue
            for lim, qq in limit_of:
                if qq == q and (q, lim) in gt:
                    trop_above = note("trop_above", [t]) | note("trop_value", [q]) | note("trop_limit", [lim])
        for w, tt in qualifies:
            if tt == t and w in counting and nodes[w][0] == "elevated_word":
                trop_above = note("trop_above", [t]) | note("trop_qualifier", [w]) or trop_above
    limited = {q for _, q in limit_of}
    qualified = {t for w, t in qualifies if w in counting and nodes[w][0] == "elevated_word"}
    trop_unknown = note("trop_unknown", {t for q, t in result_of if t in tests and q not in limited
                                         and t not in qualified})

    ecg_myo = note("ecg_myo", of_type(ECG_MYO))
    echo_abn = note("echo_abn", of_type(ECHO_ABN))
    mri_myo = note("mri_myo", of_type({"mri_consistent"}))
    mri_unclear = False if mri_myo else note("mri_unclear", of_type({"lge", "myocardial_edema"}))
    ecg_nodes = {i for i, (t, _, _) in nodes.items() if t == "ecg"}
    ecg_unclear = note("ecg_unclear", {src for _, rel, src, dst in edges
                                       if rel == "finding_of" and dst in ecg_nodes and nodes[src][0] == "untyped"})
    histology = note("histology", of_type({"histology_myocarditis"}))
    autopsy = note("autopsy", of_type({"autopsy"}))
    alternative = note("alternative", of_type(S.ALTERNATIVES))
    alt_unc = set() if alternative else {i for i, (t, p, m) in nodes.items()
                                         if t in S.ALTERNATIVES and p == "uncertain" and m == "present"
                                         and i not in other_subject}
    alternative_uncertain = note("alternative_uncertain", alt_unc)

    probable_finding = trop_above or ecg_myo or echo_abn or mri_myo
    confirmed_finding = histology or (mri_myo and trop_above)

    if alternative:
        myo = "not_a_case"
    elif (confirmed_finding or probable_finding) and alternative_uncertain:
        myo = "insufficient:alternative_cause_uncertain"
    elif confirmed_finding and (symptomatic or (autopsy and histology)):
        myo = "confirmed"
    elif confirmed_finding:
        myo = "subclinical_confirmed"
    elif probable_finding:
        myo = "probable" if symptomatic else "subclinical_probable"
    elif trop_unknown:
        myo = "insufficient:troponin_limit_unknown"
    elif ecg_unclear:
        myo = "insufficient:finding_unclear"
    elif mri_unclear:
        myo = "insufficient:mri_unclear"
    else:
        myo = "not_a_case"

    blocked = set()
    if myo in ("probable", "subclinical_probable") and trop_unknown and mri_myo and not trop_above:
        blocked.add("troponin_limit_unknown")

    criteria = [name for name, types in (("peri_chest", PERI_CHEST), ("peri_rub", {"pericardial_rub"}),
                                         ("peri_ecg", PERI_ECG), ("peri_effusion", {"pericardial_effusion"}))
                if note(name, of_type(types))]
    peri = "case" if len(criteria) >= 2 else "not_a_case"
    return {"myocarditis": myo, "pericarditis": peri, "myopericarditis": myo in CASES and peri == "case",
            "upgrade_blocked": blocked, "support": sup}


def from_verified(v, age_band: str, cmps) -> dict:
    """``grade`` on a verified graph (``pgraph.verify.Verified``) in lowered spelling."""
    import pg as P

    nodes = {n.id: (n.type, P._snake(n.polarity), P._snake(n.modality)) for n in v.graph.nodes}
    edges = [(e.id, e.rel if e.rel not in P.IR_RELATIONS else P._snake(e.rel), e.src, e.dst) for e in v.graph.edges]
    return grade(nodes, edges, age_band, cmps)
