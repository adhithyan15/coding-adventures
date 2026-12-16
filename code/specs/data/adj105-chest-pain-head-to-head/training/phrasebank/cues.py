"""cues.py -- classifier A of the phrase-bank miner: a written cue grammar with spans.

It reads ONE sentence of licensed real text and answers: which rulebook facts does this sentence
state, with what polarity, and which characters carry each fact?  The answer is a list of
``Fact(predicate, polarity, start, end, rule)`` (character offsets into the sentence), or a
*reason to refuse* the whole sentence.  Refusing is the normal outcome: a sentence is only kept
when every chest-pain concept in it is accounted for by a labelled span, because a training
sentence that states an unlabelled fact teaches a model to omit it.

How a sentence is read (in this order):

1. **age** -- ``"<n>-year-old"`` / ``"<n> years of age"`` / ``"aged <n>"``: one age fact whose
   predicate is a function of the number (over 55, under 40, else ``unmapped``).  The digits become
   an ``{AGE}`` slot and an adjacent sex word a ``{SEX}`` slot (``mine.py`` does the cutting).
2. **negation scopes** -- a pre-trigger (``denied``, ``no``, ``without``, ``negative for``, ...) opens
   a scope that runs to a hard terminator (full stop, ``but``, a new verb clause, ...).  The scope
   must parse as a *list* of short noun phrases; each item is mapped to a predicate (polarity
   ``negated``), to ``denied(ecg_acute_st_changes)`` (polarity ``present``: "no acute ST changes"
   is a rulebook fact, not its negation), or to ``unmapped``/``negated``.  The labelled span runs
   from the trigger to the end of the item, so the negation cue is always inside it (the ADJ105
   convention: a span-copying model must be able to tell "pressure" from "no pressure").
3. **positive constructions** on the text outside the scopes: pending results, troponin
   statements, vital signs (numbers are compared with the rulebook thresholds in code), ECG
   findings, symptom qualities, precipitators, associated symptoms, history items, and a few
   lexical negations that are not scopes ("non-smoker", "non-radiating", "was not pleuritic").
4. **residue** -- outside every labelled span, any remaining concept word or negation word makes
   the sentence ambiguous, and it is refused with the concept's name as the reason.

Everything is a regular expression with bounded repetition (``{0,n}``, never an unbounded ``.*``
between two optional groups), over one sentence of at most a few hundred characters.

Nothing here is a statistical model and nothing here is training text: the word lists are the
vocabulary of the *recogniser*.  ``concepts.py`` (classifier B) re-reads every kept sentence with
a different mechanism (token windows), and ``mine.py`` keeps a sentence only when both agree.
"""

from __future__ import annotations

import re
from dataclasses import dataclass, field

I = re.IGNORECASE  # noqa: E741

AGE_OVER = "demographic(age_over_55)"
AGE_UNDER = "demographic(age_under_40)"
ARM_L = "symptom_quality(radiates_left_arm)"
ARM_B = "symptom_quality(radiates_both_arms)"
DENIED_ST = "denied(ecg_acute_st_changes)"


@dataclass
class Fact:
    predicate: str
    polarity: str
    start: int
    end: int
    rule: str
    kind: str | None = None  # for unmapped facts: age_mid | former_smoker | neg_item | pending
    age: int | None = None


@dataclass
class Reading:
    facts: list[Fact] = field(default_factory=list)
    reject: str | None = None
    age_span: tuple[int, int, int] | None = None  # (start, end, digits_start) of the age phrase
    sex_span: tuple[int, int] | None = None
    trap: bool = False  # names a test (ECG, troponin) with no result: carries no fact


def age_predicate(age: int) -> tuple[str, str | None]:
    """(predicate, unmapped kind) for a stated age.  The rulebook is silent for 40..55."""
    if age > 55:
        return AGE_OVER, None
    if age < 40:
        return AGE_UNDER, None
    return "unmapped", "age_mid"


# ---------------------------------------------------------------------------
# Leakage, genericity and section gates (whole-sentence refusals)
# ---------------------------------------------------------------------------
#: words that name a diagnosis or an outcome; a presentation note must not contain the answer.
#: ``prior MI`` / ``family history of MI`` are let through by ``_mi_ok`` below.
OUTCOME = re.compile(
    r"\b(?:n?stemis?|acute coronary|acs|myocardial infarct\w{0,4}|infarct\w{0,4}|mi|heart attacks?|angina\w{0,2}|takotsubo|"
    r"dissection|aneurysm\w{0,2}|embol\w{0,6}|pericardi\w{0,6}|myocardi\w{0,6}|pneumothora\w{0,3}|occlu\w{0,6}|stenos\w{0,3}|"
    r"thromb\w{0,8}|spasm\w{0,2}|vasospas\w{0,4}|minoca|scad|wellens|diagnos\w{0,6}|angiogra\w{0,6}|catheteri[sz]\w{0,6}|pci|"
    r"percutaneous|stent\w{0,4}|bypass|cabg|echocardiogra\w{0,4}|ultrasound|ultrasono\w{0,6}|sonograph\w{0,3}|computed "
    r"tomograph\w{0,2}|ct|cta|mri|"
    r"magnetic resonance|scan\w{0,3}|x-?ray|radiograph\w{0,4}|biopsy|surgery|surgical|operation|thromboly\w{0,6}|"
    r"died|death|deceased|autopsy|discharged|cardiac arrest|resuscitat\w{0,6}|intubat\w{0,6}|ventricular fibrillation|"
    r"rupture\w{0,2}|tamponade|ischemi\w{0,2}|ischaemi\w{0,2}|coronary artery disease|cad|"
    r"cardiology|cardiologist|unstable|covid\w{0,4}|vaccin\w{0,6}|cocaine|pregnan\w{0,4})\b", I)
_MI_OK = re.compile(
    r"\b(?:history|prior|previous|known|premature)\b[^.;]{0,60}?\b(?:coronary artery disease|cad)\b|"
    r"\b(?:prior|previous|old|past|remote|history of|known)\s(?:\w{1,15}\s){0,2}?(?:myocardial infarctions?|mis?|heart "
    r"attacks?)\b|"
    r"\bfamily history\s(?:\w{1,15}\s){0,4}?(?:premature\s)?(?:myocardial infarctions?|mis?|heart attacks?|coronary "
    r"artery disease|cad)\b|"
    r"\b(?:father|mother|brother|sister|parents?|sibling)s?\s(?:\w{1,15}\s){0,5}?(?:myocardial infarctions?|mis?|heart attacks?|"
    r"coronary artery disease|cad)\b", I)
GENERIC = re.compile(
    r"\b(?:usually|typically|generally|commonly|often|frequently|rarely|studies|study|literature|reported in|guidelines?|"
    r"should|would|could|might|may be|can be|is known|are known|patients with|cases of|incidence|prevalence|mortality|"
    r"et al|review|may|patients|some cases|in some|in most|potential\w{0,3}|possibl\w{0,3}|likely|suggest\w{0,5}|"
    r"undiagnosed|suspect\w{0,3}|suspicio\w{0,3}|presumed|probabl\w{0,3}|hypothes\w{0,5})\b", I)
SECTION_OK = re.compile(
    r"\b(?:case|cases|present\w{0,7}|history|clinical|patient|report|exam\w{0,8}|investigation\w{0,2}|finding\w{0,2}|"
    r"admission|emergency|initial|evaluation|assessment|vital|laborator\w{0,3}|electrocardiogra\w{0,4}|ecg|ekg|work-?up)\b", I)
SECTION_BAD = re.compile(
    r"\b(?:abstract|introduction|discussion|conclusions?|background|literature|review|learning|teaching|key|messages?|"
    r"take-?home|perspective|limitations?|methods?|consent|ethic\w{0,4}|funding|acknowledg\w{0,6}|contributor\w{0,2}|"
    r"author\w{0,2}|conflicts?|declarations?|availability|references?|differential|diagnos\w{0,6}|aetiolog\w{0,2}|"
    r"etiolog\w{0,2}|pathophysiolog\w{0,2}|biography|footnotes?|statement|disclosures?)\b", I)


def section_ok(heading: str | None) -> bool:
    """Only case-presentation sections are read: the discussion of a case report talks about
    patients in general and names the diagnosis."""
    if not heading:
        return False
    h = heading.lstrip("#").strip()
    # two headings that name a case presentation despite a "bad" word in them
    h = re.sub(r"\bcase introduction\b|\bclinical findings and diagnostic assessment\b", "case", h, flags=I)
    return bool(SECTION_OK.search(h)) and not SECTION_BAD.search(h)


# ---------------------------------------------------------------------------
# Concept recognisers for list *items* (inside a negation scope).  An item is a short noun
# phrase; each recogniser answers "does this item name the concept?"
# ---------------------------------------------------------------------------
_ITEM = {
    "pmh(hypertension)": r"\b(?:hypertension|htn|high blood pressure|hypertensive)\b",
    "pmh(smoker)": r"\b(?:smok\w{0,4}|tobacco|cigarettes?)\b",
    "pmh(diabetes)": r"\b(?:diabet\w{0,4}|dm|t2dm|t1dm|iddm|niddm)\b",
    "pmh(prior_mi)": r"\b(?:myocardial infarctions?|mis?|heart attacks?)\b",
    "pmh(family_history_cad)": r"\bfamily history\b",
    "symptom_quality(pressure_like)": r"(?<!blood )\b(?:pressure|tightness|squeez\w{0,3}|heaviness|crushing|constrict\w{0,4})\b",
    "symptom_quality(sharp)": r"\b(?:sharp|stabbing|knife-like)\b",
    "symptom_quality(pleuritic)": r"\b(?:pleuritic|inspiration|inspiratory|deep breath\w{0,3})\b",
    "associated_symptom(diaphoresis)": r"(?<!night )\b(?:diaphore\w{0,4}|sweat\w{0,4}|clamm(?:y|iness))\b",
    "associated_symptom(nausea_vomiting)": r"\b(?:nause\w{0,4}|vomit\w{0,4}|emesis|retching)\b",
    "associated_symptom(dyspnea)": r"\b(?:dyspn\w{0,4}|dyspnoe\w{0,3}|shortness of breath|short of breath|breathless\w{0,4}|sob|"
                                   r"difficulty breathing)\b",
    "precipitator(exertional)": r"\b(?:exertion\w{0,3}|exercis\w{0,3}|effort)\b",
    "precipitator(rest)": r"\b(?:at rest|rest pain|while resting)\b",
    "precipitator(positional)": r"\b(?:position\w{0,4}|palpation|chest wall tenderness|costochondral|reproducible)\b",
    "vital_signs(tachycardia)": r"\btachycard\w{0,3}\b",
    "vital_signs(hypotension_with_chest_pain)": r"\bhypotensi\w{0,3}\b",
    "ecg(new_st_elevation)": r"\b(?:st[- ](?:segment[- ])?elevations?|(?-i:STEs?))\b",
    "ecg(new_st_depression)": r"\bst[- ](?:segment[- ])?depressions?\b",
    "ecg(new_t_wave_inversion)": r"\b(?:t[- ]wave inversions?|inverted t[- ]waves?|t[- ]wave inverted|twis?)\b",
    "ecg(new_q_waves)": r"\b(?:pathologic(?:al)? )?q[- ]?waves?\b",
}
ITEM_RX = {p: re.compile(rx, I) for p, rx in _ITEM.items()}
ST_CHANGES = re.compile(r"\b(?:(?:acute|new|dynamic|significant|ischemic|ischaemic)\s){0,3}"
                        r"(?:st[- ]?(?:segment|t|t[- ]wave)?(?:[- ]wave)?\s(?:changes?|abnormalit\w{0,3})|"
                        r"ischemic changes?|ischaemic changes?|ischemic ecg changes?|ischaemic ecg changes?)\b", I)
RADIATION = re.compile(r"\bradiat\w{0,5}\b", I)
SITE = re.compile(r"\b(?:jaw|neck|back|shoulders?|epigastri\w{0,3}|abdomen|throat|scapula\w{0,2}|interscapular|right arm|"
                  r"left arm|arms?|both arms|upper extremit\w{0,3}|elsewhere)\b", I)
CHEST_HEAD = re.compile(r"\b(?:chest|retrosternal|substernal|precordial|thoracic)\b|^(?:any |further |new |other )?"
                        r"(?:pain|discomfort|symptoms?|complaints?)$", I)
FRAGMENT = re.compile(r"^(?:type|acute|new|any|other|significant|prior|previous|chronic|severe|mild|left|right|both|bilateral|"
                      r"recent|elevations?|depressions?|inversions?|changes?|history|use|abuse|known|personal)$", I)
VERBISH = re.compile(r"\b(?:was|were|is|are|be|been|had|has|have|did|does|do|showed|shows|revealed|reveals|reported|described|"
                     r"presented|developed|complained|noted|found|seen|observed|demonstrated|consumed?|engaged?|takes?|took|"
                     r"used|uses|drinks?|drank|lives?|works?|worked|went|came|felt|feels|began|started|occurred|said|stated|"
                     r"denied|denies|admitted|endorsed)\b", I)
DET = re.compile(r"^(?:any|a|an|the|his|her|their|significant|known|personal|prior|previous|recent|other|further|associated|"
                 r"history of|a history of|any history of|evidence of|signs? of|symptoms? of|complaints? of|episodes? of)\s", I)


def CHEST_CONTEXT_OK(sentence: str) -> bool:  # noqa: N802
    """Alias used for chest-wall tenderness: the same chest-only test as for radiation."""
    return CHEST_RADIATION_OK(sentence)


def CHEST_RADIATION_OK(sentence: str) -> bool:  # noqa: N802  (reads like the constant it guards)
    """A radiation statement is about chest pain only in a sentence that names chest pain and no
    other pain site or a heart murmur ("murmur with no radiation", "nonradiating abdominal pain")."""
    return bool(re.search(r"\b(?:chest|retrosternal|substernal|precordial)\b", sentence, I)) and not re.search(
        r"\b(?:abdom\w{0,5}|paraumbilical|epigastri\w{0,3}|murmurs?|bruits?|headaches?|back pain|limbs?|legs?|knees?|"
        r"flank|pelvic|loin|liver|hypochondri\w{0,3}|right rib|right upper quadrant|toothache|neck pain|shoulder pain)\b",
        sentence, I)


def item_predicates(item: str, sentence: str) -> tuple[list[tuple[str, str]], str | None]:
    """Map one negated list item to [(predicate, polarity)], or refuse it with a reason."""
    low = item.lower().strip()
    if not low:
        return [], "empty_item"
    words = re.findall(r"[a-z0-9][a-z0-9'-]{0,30}", low)
    if len(words) > 7:
        return [], "long_item"
    if VERBISH.search(low):
        return [], "verb_in_item"
    core = low
    for _ in range(3):
        core = DET.sub("", core)
    if FRAGMENT.fullmatch(core):
        return [], "fragment_item"
    if ST_CHANGES.search(low):
        if not re.search(r"\b(?:ecg|ekg|electrocardiogra\w{0,4})\b", sentence, I):
            return [], "st_changes_without_ecg"
        return [(DENIED_ST, "present")], None
    hits = [p for p, rx in ITEM_RX.items() if rx.search(low)]
    if "pmh(family_history_cad)" in hits:
        rest = re.sub(r"\bfamily history\b", "", low)
        other = [p for p in hits if p != "pmh(family_history_cad)" and p != "pmh(prior_mi)"]
        if other:
            return [], "family_history_of_other_predicate"
        if re.search(r"\b(?:tumou?rs?|cancers?|malignan\w{0,4}|cardiomyopath\w{0,3}|arrhythmi\w{0,2}|channelopath\w{0,3}|"
                     r"valv\w{0,4}|congenital|strokes?|diabet\w{0,4}|hypertens\w{0,4}|dissection|aneurysms?)\b", rest):
            return [("unmapped", "negated")], None
        if re.search(r"\b(?:coronary|heart disease|cardiac disease|cardiovascular disease|cad|chd|ihd|cvd|cv disease|"
                     r"myocardial infarctions?|mis?|"
                     r"heart attacks?|premature|sudden cardiac death|ischa?emic heart disease)\b", rest) or \
                not re.search(r"\bof\b", rest):
            return [("pmh(family_history_cad)", "negated")], None
        return [("unmapped", "negated")], None
    if RADIATION.search(low):
        if not CHEST_RADIATION_OK(sentence) or re.search(r"\b(?:exposure|therapy|radiotherapy|ionizing|dose)\b", low):
            return [], "radiation_not_chest_pain_radiation"
        if hits:
            return [], "radiation_with_other_concept"
        sites = [m.group(0).lower() for m in SITE.finditer(low)]
        if not sites or all(s in ("arms", "both arms", "upper extremities", "upper extremity") for s in sites) and \
                not re.search(r"\b(?:right|left)\b", low):
            return [(ARM_L, "negated"), (ARM_B, "negated")], None
        if sites == ["left arm"]:
            return [(ARM_L, "negated")], None
        if any("arm" in s or "extremit" in s for s in sites):
            return [], "radiation_mixed_arm_sites"
        return [("unmapped", "negated")], None
    if "symptom_quality(pressure_like)" in hits and not re.fullmatch(
            r"(?:chest\s)?(?:pressure|tightness|heaviness|squeezing|crushing)(?:[- ]like)?(?:\s(?:pain|sensation|discomfort))?"
            r"(?:\sin\s(?:the|his|her)\schest)?", core):
        return [], "ambiguous_pressure_item"
    if "pmh(prior_mi)" in hits and not re.search(r"\b(?:myocardial infarctions?|mis?|heart attacks?)\b", low):
        hits.remove("pmh(prior_mi)")
    if re.search(r"\b(?:former|ex-?|quit|stopped|previous|past)\b", low) and "pmh(smoker)" in hits:
        return [], "former_smoker_in_negation"
    if re.search(r"\b(?:marijuana|cannabis|illicit|recreational|e-?cig\w{0,8}|vap\w{0,4})\b", low):
        return [], "non_tobacco_smoking"
    if "symptom_quality(pleuritic)" in hits and "associated_symptom(dyspnea)" in hits:
        hits.remove("symptom_quality(pleuritic)")
    if "precipitator(positional)" in hits and re.search(r"\b(?:palpation|tender\w{0,4})\b", low) and \
            not CHEST_CONTEXT_OK(sentence):
        return [], "tenderness_not_chest_wall"
    if re.search(r"\btender\w{0,4}\b", low) and "precipitator(positional)" not in hits:
        if re.search(r"\b(?:abdominal|epigastric|calf|leg|joint|muscle)\b", low):
            return [("unmapped", "negated")], None
        return [], "ambiguous_tenderness"
    if re.search(r"\b(?:troponins?|ctn\w{0,2})\b", low):
        return [], "troponin_in_negation_list"
    if re.search(r"\b(?:hemodynamic|haemodynamic|vital)\w{0,6}\b", low):
        return [], "vitals_in_negation_list"
    if re.search(r"\b(?:ecg|ekg|electrocardiogra\w{0,4}|abnormalit\w{0,3}|changes?)\b", low) and not hits:
        return [], "ambiguous_ecg_negation"
    if len(hits) > 1:
        return [], "item_names_two_predicates"
    if hits:
        return [(hits[0], "negated")], None
    if CHEST_HEAD.search(low):
        return [], "negates_chest_pain"
    if not re.search(r"[a-z]{3,}", core):
        return [], "fragment_item"
    return [("unmapped", "negated")], None


# ---------------------------------------------------------------------------
# Negation scopes
# ---------------------------------------------------------------------------
TRIGGER = re.compile(
    r"\b(?:denie[sd]|denying|no|without|negative for|absence of|did not (?:have|report|complain of|experience|endorse)|"
    r"does not (?:have|report)|never had|has not had|had not had)\b", I)
TERMINATOR = re.compile(
    r"[.;:!?()\[\]]|\b(?:but|however|although|though|except|apart from|aside from|besides|other than|which|who|whom|whose|that|"
    r"while|whereas|because|since|as|after|before|until|when|where|despite|then|so)\b|,?\s(?:and|or)\s(?=(?:he|she|the patient|"
    r"his|her|they|there|it|this|these|those|was|were|had|has|is|are|did|reported|described|presented|developed|complained|"
    r"noted|endorsed|admitted)\b)|"
    r"\s(?=(?:was|were|is|are|had|has|have|did|does|on|in|at|during|upon|following|over)\b)", I)
SPLIT = re.compile(r"\s{0,3},\s{0,3}(?:and/or\s|and\s|or\s|nor\s)?|\s(?:and/or|and|or|nor)\s", I)
LEAD_TAIL = re.compile(r"\s(?:in|across|over)\s(?:the\s)?(?:leads?\s|v\d|ii\b|iii\b|avf\b|avl\b|inferior\b|anterior\b|"
                       r"lateral\b|precordial\b|septal\b)", I)
PREPOSITIONAL_OK = re.compile(r"^(?:on|in|at|during|upon|following|over)\s", I)


def _scope_end(s: str, start: int) -> int:
    """End (exclusive) of the scope that starts at ``start``.  Prepositions end a scope only when
    what follows is not part of the item ("pain on exertion" is one item, "no ST elevation in
    leads V1-V3" keeps the lead list): the caller re-joins those."""
    m = TERMINATOR.search(s, start)
    return m.start() if m else len(s.rstrip("."))


def negation_scopes(s: str) -> tuple[list[Fact], list[tuple[int, int]], str | None]:
    """All negation scopes of a sentence: (facts, consumed ranges, refusal)."""
    facts: list[Fact] = []
    consumed: list[tuple[int, int]] = []
    for m in TRIGGER.finditer(s):
        if any(a <= m.start() < b for a, b in consumed):
            continue
        if re.search(r"\b(?:such as|including|like|e\.g\.|for example|particularly|especially)\b", s[m.end():m.end() + 70], I):
            return [], [], "negated_category_with_examples"
        a = m.end()
        # an article or "any" after the trigger belongs to the items ("denied any nausea")
        end = _scope_end(s, a)
        # re-attach a prepositional tail that belongs to the item ("on exertion", "in leads II, III and aVF")
        while end < len(s):
            nxt = re.match(r"\s(?:on|in|at|during|upon|with|over)\s(?:[\w/-]{1,20}(?:,?\s(?:and\s)?|\s)?){1,6}",
                           s[end:end + 80], I)
            if not nxt:
                break
            tail = nxt.group(0)
            if VERBISH.search(tail) or re.search(r"\b(?:he|she|patient|presentation|admission|arrival|examination|time|"
                                                  r"the emergency)\b", tail, I):
                break
            new_end = _scope_end(s, end + len(tail.rstrip(", ")))
            if new_end <= end:
                break
            end = new_end
        body = s[a:end]
        if end < len(s) and s[end] in "()[]":
            return [], [], "parenthesis_inside_negation"
        if not body.strip():
            return [], [], "empty_negation_scope"
        if re.search(r"\d", body) and not re.search(r"\b(?:leads?|v\d|ii|iii|avf|avl)\b", body, I):
            return [], [], "digits_in_negation_scope"
        # a lead list ("in leads II, III and aVF") belongs to the item before it, not to the list
        lt = LEAD_TAIL.search(body)
        list_body = body[:lt.start()] if lt else body
        # split into items with their offsets
        pos = a
        items: list[tuple[int, int]] = []
        seps = [mm.group(0) for mm in SPLIT.finditer(list_body)]
        for part in SPLIT.split(list_body):
            if part is None:
                continue
            j = s.find(part, pos)
            if j < 0:
                return [], [], "item_offset"
            if part.strip():
                lead = len(part) - len(part.lstrip())
                items.append((j + lead, j + len(part.rstrip())))
            pos = j + len(part)
        if not items or len(items) > 12:
            return [], [], "negation_list_shape"
        if lt:
            items[-1] = (items[-1][0], end)
        mapped: dict[tuple[str, str], int] = {}
        item_preds: list[set[str]] = []
        prev_st = False
        for ia, ib in items:
            it = s[ia:ib]
            if prev_st and re.fullmatch(r"(?:new\s)?(?:elevations?|depressions?)", it, I):
                kind = "ecg(new_st_elevation)" if it.lower().rstrip("s").endswith("elevation") else "ecg(new_st_depression)"
                preds, why = [(kind, "negated")], None
            else:
                preds, why = item_predicates(it, s)
            if why:
                return [], [], why
            item_preds.append({p for p, _ in preds if p != "unmapped"})
            prev_st = any(p in ("ecg(new_st_elevation)", "ecg(new_st_depression)") for p, _ in preds)
            if re.search(r"\bfamily history\b", it, I) and (ia, ib) != items[-1]:
                return [], [], "family_history_list_ellipsis"
            for p, pol in preds:
                if p == "unmapped":
                    facts.append(Fact(p, pol, m.start(), ib, "neg_scope", kind="neg_item"))
                else:
                    mapped[(p, pol)] = ib  # a predicate named twice in one list: span to its last item
        # NegEx's classic failure: ", and <new clause>" inside a list.  A conjunction may join the last
        # item, or two items that name the same predicate ("nausea and vomiting"); anything else is refused.
        if len(seps) == len(items) - 1:
            for k, sep in enumerate(seps[:-1]):
                if re.search(r"\b(?:and|or|nor)\b", sep, I) and not (item_preds[k] and item_preds[k] == item_preds[k + 1]):
                    return [], [], "conjunction_inside_negation_list"
        for (p, pol), ib in mapped.items():
            facts.append(Fact(p, pol, m.start(), ib, "neg_scope"))
        consumed.append((m.start(), end))
    return facts, consumed, None


# ---------------------------------------------------------------------------
# Positive constructions (applied to text outside negation scopes)
# ---------------------------------------------------------------------------
W = r"[\w'/-]{1,20}"  # one word, bounded

POSITIVE: list[tuple[str, str, str, re.Pattern]] = []  # (rule id, predicate, polarity, regex)


def _p(rid: str, pred: str, pol: str, rx: str) -> None:
    POSITIVE.append((rid, pred, pol, re.compile(rx, I)))


# -- pending results (unmapped / pending) -------------------------------------------------------
_p("pending_1", "unmapped", "pending",
   rf"\b(?:troponins?|d-?dimer|cultures?|labs?|laboratory (?:results?|tests?|studies)|blood tests?|results?|cardiac enzymes|"
   rf"biomarkers?)\b(?:\s{W}){{0,6}}?\s(?:(?:was|were|is|are|remained|remain)\s)?(?:still\s)?(?:pending|awaited|"
   rf"not yet (?:available|back|resulted))\b")
# -- troponin -----------------------------------------------------------------------------------
TROP_NOUN = r"(?:(?:high[- ]sensitivity|hs-?|serial|repeat|repeated|initial|first|subsequent|cardiac|two|both)\s){0,3}" \
            r"(?:troponins?(?:\s[it]\b)?|hs-?ctn[it]|ctn[it]|hstn[it])(?:\s(?:levels?|values?|assays?|tests?|measurements?))?"
_p("trop_rise_1", "biomarker(troponin_dynamic_rise)", "present",
   rf"\b{TROP_NOUN}(?:\s{W}){{0,8}}?\s(?:rose|risen|rising|increased from|increased to|uptrend\w{{0,3}}|up-?trend\w{{0,3}}|"
   rf"trended up\w{{0,3}}|peaked|a rise|a dynamic rise|dynamic(?:ally)? (?:rise|rising|increase)|"
   rf"(?:significant|subsequent|further) (?:rise|increase))\b(?:\s(?:from|to)\s[\d.,]{{1,8}}(?:\s(?:ng/l|ng/ml|pg/ml|"
   rf"µg/l|ug/l))?)?")
_p("trop_rise_2", "biomarker(troponin_dynamic_rise)", "present",
   rf"\b(?:rising|uptrending|increasing|dynamic)\s{TROP_NOUN}\b")
_p("trop_serial_neg_1", "biomarker(troponin_undetectable_serial)", "present",
   rf"\b(?:serial|repeat|repeated|two|both|subsequent|consecutive)\s(?:(?:high[- ]sensitivity|hs-?|cardiac)\s)?"
   rf"(?:troponins?(?:\s[it]\b)?|hs-?ctn[it]|ctn[it])(?:\s(?:levels?|values?|measurements?|tests?))?"
   rf"(?:\s{W}){{0,6}}?\s(?:were|was|remained|returned)\s(?:\w{{1,12}}\s)??(?:within (?:the )?normal (?:limits|range)|"
   rf"negative|normal|undetectable|unremarkable)\b")
_p("trop_static_neg_1", "biomarker(troponin_elevated_static)", "negated",
   rf"\b{TROP_NOUN}(?:\s{W}){{0,6}}?\s(?:was|were|is|are|remained)\s(?:\w{{1,12}}\s)??(?:within (?:the )?normal "
   rf"(?:limits|range)|negative|normal|undetectable|unremarkable|not elevated)\b")
_p("trop_static_neg_2", "biomarker(troponin_elevated_static)", "negated",
   rf"\b(?:normal|negative|undetectable)\s{TROP_NOUN}\b")
_p("trop_static_1", "biomarker(troponin_elevated_static)", "present",
   rf"\b{TROP_NOUN}(?:\s{W}){{0,6}}?\s(?:was|were|is|are)\s(?:\w{{1,12}}\s)??(?:elevated|raised|high|positive|increased)\b"
   rf"(?:\s(?:at|to)\s[\d.,]{{1,8}}(?:\s(?:ng/l|ng/ml|pg/ml|µg/l|ug/l))?)?")
_p("trop_static_2", "biomarker(troponin_elevated_static)", "present",
   r"\b(?:elevated|raised|high|positive|increased)\s(?:(?:high[- ]sensitivity|hs-?|cardiac)\s)?"
   r"(?:troponins?(?:\s[it]\b)?|hs-?ctn[it]|ctn[it])(?:\s(?:levels?|values?))?(?:\s(?:of|at)\s[\d.,]{1,8}"
   r"(?:\s(?:ng/l|ng/ml|pg/ml|µg/l|ug/l))?)?")
# -- ECG ----------------------------------------------------------------------------------------
LEADTOK = r"(?:I{1,3}|aV[RLF]|V\d{1,2}(?:\s?(?:[-–]|to|through)\s?V?\d{1,2})?|(?:high\s)?(?:inferior|anterior|lateral|septal|" \
          r"precordial|limb|anteroseptal|anterolateral|inferolateral|antero-lateral|infero-lateral|inferoposterior))\b"
LEADS = rf"(?:\s(?:in|across|over)\s(?:the\s)?(?:leads?\s)?{LEADTOK}(?:(?:,\s|\sand\s|,\sand\s|\s){LEADTOK}){{0,10}}" \
        rf"(?:\sleads?)?)?"
_p("ecg_ste", "ecg(new_st_elevation)", "present",
   rf"\b(?:(?:new|acute|marked|significant|diffuse|subtle|mild|\d(?:\.\d)?\s?mm)\s){{0,2}}"
   rf"(?:st[- ](?:segment[- ])?elevations?|(?-i:STEs?)\b){LEADS}")
_p("ecg_std", "ecg(new_st_depression)", "present",
   rf"\b(?:(?:new|acute|marked|significant|diffuse|subtle|mild|reciprocal|\d(?:\.\d)?\s?mm)\s){{0,2}}"
   rf"st[- ](?:segment[- ])?depressions?{LEADS}")
_p("ecg_twi", "ecg(new_t_wave_inversion)", "present",
   rf"\b(?:(?:new|deep|symmetric(?:al)?|biphasic|diffuse)\s){{0,2}}(?:t[- ]wave inversions?|inverted t[- ]waves?|"
   rf"t[- ]waves? inversions?){LEADS}")
_p("ecg_q", "ecg(new_q_waves)", "present",
   rf"\b(?:(?:new|pathologic(?:al)?|deep|significant)\s){{0,2}}q[- ]?waves?{LEADS}")
_p("ecg_normal", DENIED_ST, "present",
   r"\b(?:(?:ecg|ekg|electrocardiogra\w{0,4})\s(?:\w{1,15}\s){0,3}?(?:was|were|is|showed|revealed|demonstrated)\s"
   r"(?:\w{1,12}\s)??(?:normal|unremarkable)|(?:normal|unremarkable)\s(?:\d{1,2}-lead\s)?(?:ecg|ekg|electrocardiogram))\b")
# -- vital signs --------------------------------------------------------------------------------
_p("vitals_wnl_1", "vital_signs(within_normal_limits)", "present",
   r"\b(?:(?:his|her|the|initial|admission)\s)?vital signs?\s(?:\w{1,12}\s){0,3}?(?:were|was|are|remained)\s(?:\w{1,12}\s)??"
   r"(?:within (?:the )?normal (?:limits|range)|within normal parameters|normal|stable|unremarkable)\b")
_p("vitals_wnl_2", "vital_signs(within_normal_limits)", "present",
   r"\b(?:h(?:a)?emodynamically stable|normal vital signs|stable vital signs|vital signs within normal limits)\b")
_p("tachy_word", "vital_signs(tachycardia)", "present",
   r"(?<!ventricular )(?<!atrial )(?<!junctional )(?<!reentrant )(?<!re-entrant )(?<!nodal )\b(?:sinus\s)"
   r"?tachycardi[ac]\b(?:\s(?:at|of|to|with)\s\d{2,3}"
   r"(?:\s?(?:bpm|beats/min|beats per minute|/min))?)?")
_p("hypot_word", "vital_signs(hypotension_with_chest_pain)", "present",
   r"\bhypotensi(?:on|ve)\b(?:\s(?:at|of|with)\s(?:a\s)?(?:blood pressure of\s)?\d{2,3}/\d{2,3}(?:\s?mm\s?hg)?)?")
# -- symptom quality ----------------------------------------------------------------------------
_p("pressure_1", "symptom_quality(pressure_like)", "present",
   rf"\b(?:(?:pressure|squeezing|crushing|constricting|constrictive|oppressive|compressive|pressing|"
   rf"heavy|vise-like|band-like)(?:[- ]like|[- ]type)?(?:,?\s(?:and|or)\s{W})?\s(?:{W}\s){{0,2}}?(?:chest\s)?"
   rf"(?:pain|discomfort|sensation|feeling))\b")
_p("pressure_2", "symptom_quality(pressure_like)", "present",
   r"\b(?:chest|retrosternal|substernal)\s(?:pressure|tightness|heaviness)\b|\b(?:tightness|heaviness|pressure)\s(?:in|on|across)\s"
   r"(?:the|his|her)\s(?:\w{1,12}\s)?chest\b")
_p("pressure_3", "symptom_quality(pressure_like)", "present",
   rf"\b(?:described|characterized|characterised)\s(?:\w{{1,12}}\s){{0,2}}?as\s(?:a\s)?(?:{W}\s){{0,2}}?(?:pressure|tightness|"
   rf"squeezing|heaviness|crushing)(?:[- ]like)?\b")
_p("sharp_1", "symptom_quality(sharp)", "present",
   rf"\b(?:sharp|stabbing|knife-like|lancinating)(?:,?\s(?:and|or)\s{W})?\s(?:{W}\s){{0,2}}?(?:chest\s)?(?:pain|discomfort)\b")
_p("sharp_2", "symptom_quality(sharp)", "present",
   rf"\b(?:described|characterized|characterised)\s(?:\w{{1,12}}\s){{0,2}}?as\s(?:a\s)?(?:{W}\s){{0,1}}?(?:sharp|stabbing)\b")
_p("sharp_3", "symptom_quality(sharp)", "present",
   r"\b(?:pain|discomfort)\s(?:was|is|being)\s(?:(?:also|very|described as|characterized as)\s)?"
   r"(?P<x>(?:sharp|stabbing)(?:,?\s(?:and|or)\s(?:sharp|stabbing))?)\b")
_p("pressure_4", "symptom_quality(pressure_like)", "present",
   r"\b(?:pain|discomfort)\s(?:was|is|being)\s(?:(?:also|very|described as|characterized as)\s)?"
   r"(?P<x>(?:pressure-like|squeezing|crushing|oppressive|constricting|tight|heavy)(?:,?\s(?:and|or)\s(?:pressure-like|"
   r"squeezing|crushing|oppressive|constricting|tight|heavy))?)\b")
_p("pleuritic_1", "symptom_quality(pleuritic)", "present", r"\bpleuritic\b(?:\s(?:chest\s)?(?:pain|discomfort))?")
_p("pleuritic_2", "symptom_quality(pleuritic)", "present",
   rf"\b(?:worse|worsen\w{{0,3}}|exacerbat\w{{0,4}}|aggravat\w{{0,4}}|increas\w{{0,4}}|intensif\w{{0,5}})\s(?:{W}\s){{0,2}}?"
   rf"(?:with|on|by|during|upon)\s(?:deep\s)?(?:inspiration|breathing|breaths?|inhalation|respiration)\b")
_p("arm_both", ARM_B, "present",
   rf"\bradiat\w{{0,5}}\s(?:{W}\s){{0,6}}?(?:both (?:upper )?(?:arms|upper extremities)|bilateral (?:upper )?(?:arms|"
   rf"upper extremities)|(?:the )?(?:left and right|right and left) (?:upper )?arms)\b")
_p("arm_left", ARM_L, "present",
   rf"\bradiat\w{{0,5}}\s(?:{W}\s){{0,6}}?(?:the\s|his\s|her\s)?left (?:upper\s)?(?:arm|upper extremity)\b")
_p("arm_neg_1", ARM_L, "negated", r"\bnon-?radiating\b|\bdid not radiate\b|\bwas not radiating\b|\bwithout radiation\b")
# -- associated symptoms ------------------------------------------------------------------------
_p("diaph", "associated_symptom(diaphoresis)", "present",
   r"(?<!night )\b(?:(?:profuse|cold|associated)\s)?(?:diaphore(?:sis|tic)|sweating|sweats|sweaty|clammy|clamminess|a "
   r"cold sweat)\b")
_p("nv", "associated_symptom(nausea_vomiting)", "present",
   r"\b(?:nausea|nauseous|nauseated|vomiting|vomited|emesis|retching)(?:(?:,\s|\sand\s|\sor\s|,\sand\s)"
   r"(?:\w{1,12}\s){0,3}?(?:nausea|vomiting|emesis|vomited))?\b")
_p("dysp", "associated_symptom(dyspnea)", "present",
   r"\b(?:(?:acute|progressive|worsening|associated|mild|severe|sudden-onset|new-onset)\s)?(?:dyspn(?:ea|oea)|"
   r"shortness of breath|short of breath|breathless(?:ness)?|difficulty breathing)\b")
# -- precipitators ------------------------------------------------------------------------------
_p("exert_1", "precipitator(exertional)", "present",
   rf"\bexertional\s(?:{W}\s){{0,1}}?(?:chest\s)?(?:pain|discomfort|chest pain|tightness|pressure)\b")
_p("exert_2", "precipitator(exertional)", "present",
   rf"\b(?:on|with|during|upon|after|while|by)\s(?:(?:minimal|minor|mild|moderate|heavy|strenuous|light|any|slight|"
   rf"physical|the|even|ordinary|vigorous)\s){{0,2}}(?:exertion|exercise|exercising|physical "
   rf"(?:activity|exertion|effort)|effort|climbing\s(?:{W}\s)?stairs|walking\s(?:uphill|up\s(?:a\s)?(?:hill|stairs))|"
   rf"running|jogging|heavy lifting)\b")
_p("rest_1", "precipitator(rest)", "present",
   r"\b(?:at rest|while (?:resting|sleeping|asleep|sitting|lying in bed)|during sleep|from (?:his |her )?sleep)\b")
_p("pos_1", "precipitator(positional)", "present",
   r"\b(?:positional|position-dependent|postural)\b(?:\s(?:chest\s)?(?:pain|discomfort|component))?")
_p("pos_2", "precipitator(positional)", "present",
   rf"\b(?:worse|worsen\w{{0,3}}|aggravat\w{{0,4}}|exacerbat\w{{0,4}}|increas\w{{0,4}}|relieved|improv\w{{0,4}}|better|"
   rf"eased|alleviated)\s(?:{W}\s){{0,3}}?(?:by|with|on|when|in)\s(?:{W}\s){{0,2}}?(?:lying (?:flat|supine|down)|"
   rf"(?:the\s)?supine position|leaning forward|sitting (?:up|forward)|movement|moving|position(?:al)? changes?|changes? in "
   rf"position|twisting|bending)\b")
_p("pos_3", "precipitator(positional)", "present",
   rf"\b(?:reproducible|reproduced|elicited|provoked)\s(?:{W}\s){{0,3}}?(?:by|on|with)\s(?:{W}\s){{0,2}}?palpation\b|"
   rf"\b(?:chest wall|costochondral|sternal|parasternal)\s(?:point\s)?tenderness\b|\btender(?:ness)?\s(?:to|on)\spalpation\b")
_p("pos_neg_1", "precipitator(positional)", "negated", r"\bnot positional\b|\bnon-?positional\b")
_p("pleur_neg_1", "symptom_quality(pleuritic)", "negated", r"\bnot pleuritic\b|\bnon-?pleuritic\b")
_p("exert_neg_1", "precipitator(exertional)", "negated", r"\bnot exertional\b|\bnon-?exertional\b")
# -- history -----------------------------------------------------------------------------------
_p("smoker_neg_1", "pmh(smoker)", "negated",
   r"\b(?:(?:a\s)?(?:lifelong\s|life-long\s)?(?:non-?smoker|never[- ]smoker)|never smoked|does not smoke|did not smoke)\b")
_p("smoker_former", "unmapped", "present",
   rf"\b(?:(?:a\s)?(?:former|ex-?|previous|past)[- ]smoker|quit smoking(?:\s(?:{W}\s){{0,3}}?ago)?|stopped smoking"
   rf"(?:\s(?:{W}\s){{0,3}}?ago)?|former tobacco use|history of (?:prior|previous|past) smoking)\b")
_p("smoker_1", "pmh(smoker)", "present",
   rf"\b(?:(?:a\s)?(?:current|active|daily|heavy|chronic|regular)\s(?:cigarette\s|tobacco\s)?smoker|smoker|smokes(?:\s{W}){{0,4}}|"
   rf"(?:cigarette|tobacco)\s(?:smoking|use|abuse|dependence)|smoking(?:\shistory)?(?:\sof\s[\d.]{{1,4}}\s(?:pack[- ]years?))?|"
   rf"[\d.]{{1,4}}[- ]pack[- ]years?(?:\s(?:of\s)?(?:smoking|tobacco))?(?:\shistory)?|tobacco)\b")
_p("htn_1", "pmh(hypertension)", "present",
   r"(?<!developed )(?<!grade )(?<!grade i )(?<!grade ii )(?<!grade iii )(?<!severe )(?<!acute )\b(?:(?:essential|"
   r"arterial|systemic|treated|uncontrolled|poorly controlled|long-standing|longstanding|chronic)\s)?"
   r"(?:hypertension|htn|high blood pressure)\b")
_p("dm_neg_1", "pmh(diabetes)", "negated", r"\bnon-?diabetic\b")
_p("dm_1", "pmh(diabetes)", "present",
   r"\b(?:(?:insulin-dependent|non-insulin-dependent|insulin-requiring|insulin-treated|uncontrolled|poorly controlled|"
   r"well-controlled|type\s?(?:2|ii|1|i))\s)?(?:diabetes(?:\smellitus)?(?:\s(?:type\s?(?:2|ii|1|i)))?|diabetic|t2dm|t1dm|"
   r"iddm|niddm|dm(?:\s?(?:2|ii|1))?)\b")
_p("priormi_1", "pmh(prior_mi)", "present",
   r"\b(?:prior|previous|old|past|remote|history of(?:\sa)?|known)\s(?:\w{1,15}\s){0,2}?(?:myocardial infarctions?|mis?|"
   r"heart attacks?)\b")
_p("famhx_neg_1", "pmh(family_history_cad)", "negated",
   r"\bfamily history\s(?:was|is)\s(?:\w{1,12}\s)??(?:unremarkable|non-?contributory|negative)\b|"
   r"\b(?:unremarkable|non-?contributory|negative)\sfamily history\b")
_p("famhx_1", "pmh(family_history_cad)", "present",
   r"\b(?:a\s)?(?:strong\s|positive\s|significant\s)?family history\s(?:of\s)?(?:\w{1,15}\s){0,2}?(?:premature\s)?"
   r"(?:coronary artery disease|cad|coronary heart disease|ischemic heart disease|ischaemic heart disease|heart disease|"
   r"cardiac disease|cardiovascular disease|myocardial infarctions?|mis?|heart attacks?|sudden cardiac death)\b|"
   r"\b(?:his|her)\s(?:father|mother|brother|sister|parents?)\s(?:\w{1,15}\s){0,5}?(?:myocardial infarctions?|mis?|"
   r"heart attacks?|coronary artery disease|cad)(?:\s(?:at|aged)\s(?:the\sage\sof\s)?\d{2})?\b")

# numeric vitals, read in code (the thresholds are the rulebook's, not a judgement about prose)
HR_RX = re.compile(r"\b(?:heart rate|pulse(?: rate)?|hr)\b(?:\s(?:was|of|at|is|reached|measured)){0,2}(?:\s[a-z]{1,10})?"
                   r"\s?[:=]?\s?(\d{2,3})(?:\s?(?:bpm|beats/min|beats per minute|beats/minute|/min|b\.p\.m\.))?", I)
BP_RX = re.compile(r"\b(?:blood pressure|bp)\b(?:\s(?:was|of|at|is|reached|measured)){0,2}(?:\s[a-z]{1,10})?"
                   r"\s?[:=]?\s?(\d{2,3})\s?/\s?(\d{2,3})(?:\s?mm\s?hg)?", I)
#: rhythm statements and similar wording that state no rulebook fact; consumed so the residue check accepts them
NEUTRAL = re.compile(r"\b(?:normal\s)?sinus rhythm\b|\bnormal heart sounds\b", I)
NON_TOBACCO = re.compile(r"\b(?:marijuana|cannabis|vap\w{0,4}|e-?cig\w{0,8}|crack|methamphetamine|hookah|shisha)\b", I)
OTHER_HTN = re.compile(r"\b(?:pulmonary|portal|intracranial|ocular|gestational|pregnancy-induced|renovascular)\s(?:arterial\s)?"
                       r"hypertension\b|\bhypertensive\s(?:emergency|urgency|crisis|heart disease)\b|\bdiabetes insipidus\b", I)
BEFORE_EXERT = re.compile(r"\b(?:dyspn\w{0,4}|dyspnoe\w{0,3}|breath\w{0,4}|fatigue|palpitations?|syncope|dizziness|"
                          r"relie\w{0,4}|resolv\w{0,3}|improv\w{0,4}|subsid\w{0,4}|eas\w{0,3}|abat\w{0,4}|better|disappear\w{0,3})"
                          r"\W{1,3}(?:\w{1,15}\W{1,3}){0,2}$", I)
TROP_CHANGE = re.compile(r"\b(?:rose|risen|rising|peak\w{0,3}|trend\w{0,4}|uptrend\w{0,3}|downtrend\w{0,3}|"
                         r"normali[sz]\w{0,4}|subsequent\w{0,2}|initially|initial|later|then|repeat\w{0,2}|follow-?up|"
                         r"elevat\w{0,4}|increas\w{0,4}|decreas\w{0,4}|declin\w{0,4})\b", I)
ECG_OVER_TIME = re.compile(r"\b(?:resolution|resolv\w{0,3}|regress\w{0,4}|normali[sz]\w{0,5}|returned to|returning to|"
                           r"disappear\w{0,4}|evolv\w{0,4}|evolution|changed to|no longer|previously|prior ecg|initial ecg)\b", I)
PAST_EPISODE = re.compile(r"\b(?:past medical history|medical history|years? ago|months? ago|previous(?:ly)?|in the past|"
                          r"prior (?:episode|admission|hospitali[sz]ation)s?|hospitali[sz]ation for|allerg\w{0,3}|caused|"
                          r"side effects?)\b", I)
CHEST_SYMPTOM = re.compile(r"\b(?:pain|discomfort|tightness|pressure|heaviness|ache|symptoms?)\b", I)

# ---------------------------------------------------------------------------
# Residue: concept words that must not remain outside a labelled span
# ---------------------------------------------------------------------------
RESIDUE = [(name, re.compile(rx, I)) for name, rx in [
    ("troponin", r"\b(?:troponins?|ctn[it]?|hs-?ctn\w{0,2}|cardiac enzymes|cardiac biomarkers?|ck-?mb|upper (?:reference )?limit|"
                 r"rise (?:and|or) fall|(?:elevated|raised|normal) levels?)\b"),
    ("ecg", r"\b(?:st|st[- ]segments?|st[- ]t|t[- ]waves?|q[- ]?waves?|j[- ]point|(?-i:STEs?|TWIs?))\b"),
    ("vitals", r"\b(?:tachycard\w{0,3}|bradycard\w{0,3}|hypotens\w{0,3}|blood pressure|bp|heart rate|hr|pulse|vital\w{0,4}|"
               r"h(?:a)?emodynamic\w{0,6}|shock)\b"),
    ("diaphoresis", r"\b(?:diaphore\w{0,4}|sweat\w{0,4}|clamm\w{0,5})\b"),
    ("nausea", r"\b(?:nause\w{0,4}|vomit\w{0,4}|emesis|retching)\b"),
    ("dyspnea", r"\b(?:dyspn\w{0,4}|dyspnoe\w{0,3}|short\w{0,4} of breath|breathless\w{0,4}|sob|breathing|respiratory "
                r"distress)\b"),
    ("smoking", r"\b(?:smok\w{0,4}|tobacco|cigarettes?|pack[- ]years?)\b"),
    ("history", r"\b(?:hypertens\w{0,3}|htn|diabet\w{0,4}|dm|t2dm|myocardial|heart attacks?|family history|father|mother|"
                r"brother|sister|siblings?|parents?)\b"),
    ("quality", r"(?<!blood )\b(?:pressure|tightness|squeez\w{0,3}|heav\w{0,5}|crushing|sharp|stabbing|pleuritic|"
                r"inspirat\w{0,4}|radiat\w{0,5}|burning|dull|aching|tearing|ripping|tight|crushing|oppressive)\b"),
    ("precipitator", r"\b(?:exert\w{0,5}|exercis\w{0,3}|effort|exertion|activity|activities|at rest|resting|rest|"
                 r"sleep\w{0,3}|asleep|position\w{0,4}|"
                     r"postural|palpation|tender\w{0,4}|lying|leaning|supine|movement|walking|climbing|running)\b"),
    ("pending", r"\b(?:pending|awaited|awaiting)\b"),
    ("age", r"\b(?:year[-\u2010\u2011 ]old|years?[-\u2010\u2011 ]old|years? of age|aged|age)\b"),
    ("negation", r"\b(?:no|not|never|none|nor|neither|without|den(?:y|ies|ied|ying)|negative|absent|absence|free of|"
                 r"lack(?:s|ed|ing)?|ruled? out|excluded|unremarkable|"
                 r"normal)\b|n't|\bnon-"),
]]
ECG_NOUN = re.compile(r"\b(?:\d{1,2}-lead\s)?(?:ecg|ekg|electrocardiogra\w{0,4})s?\b", I)
ACQUIRE = re.compile(r"\b(?:was|were)\s(?:\w{1,12}\s)??(?:obtained|performed|done|drawn|sent|ordered|recorded|taken|repeated|"
                     r"requested|measured|checked|carried out)\b", I)
RESULT = re.compile(r"\b(?:showed|shows|revealed|demonstrated|reveals|found|noted|consistent|suggestive|compatible|"
                    r"significant|elevat\w{0,4}|rais\w{0,3}|positive|negative|normal|abnormal\w{0,5}|changes?|rhythm|"
                    r"sinus|deviation|block|interval|axis)\b", I)


def _overlaps(a: int, b: int, ranges: list[tuple[int, int]]) -> bool:
    return any(a < y and x < b for x, y in ranges)


def classify(s: str) -> Reading:
    """Classifier A over one sentence (already cleaned by the miner)."""
    out = Reading()
    if OUTCOME.search(_MI_OK.sub(" ", ST_CHANGES.sub(" ", s))):
        out.reject = "outcome_or_diagnosis_word"
        return out
    if GENERIC.search(s):
        out.reject = "generic_statement"
        return out
    if NON_TOBACCO.search(s):
        out.reject = "non_tobacco_smoking"
        return out
    if OTHER_HTN.search(s):
        out.reject = "not_a_history_of_essential_hypertension_or_diabetes"
        return out
    taken: list[tuple[int, int]] = []
    # 1. age
    ages = list(re.finditer(r"\b(\d{1,3})(?:[-\u2010\u2011 ](?:years?|yrs?)[-\u2010\u2011 ]old|\syears?\sof\sage)\b|"
                            r"\baged\s(\d{1,3})\b", s, I))
    if len(ages) > 1:
        out.reject = "several_ages"
        return out
    if ages:
        m = ages[0]
        n = int(m.group(1) or m.group(2))
        if n < 18 or n > 100:
            out.reject = "age_outside_adult_range"
            return out
        pred, kind = age_predicate(n)
        ds = m.start(1) if m.group(1) else m.start(2)
        out.facts.append(Fact(pred, "present", m.start(), m.end(), "age", kind=kind, age=n))
        out.age_span = (m.start(), m.end(), ds)
        taken.append((m.start(), m.end()))
        sx = re.match(r"\s(man|woman|male|female|gentleman|lady)\b", s[m.end():], I)
        if sx:
            out.sex_span = (m.end() + 1, m.end() + sx.end())
            taken.append(out.sex_span)
    # 2. negation scopes (lexical negations such as "non-smoker" are read below, not as scopes)
    nfacts, scopes, why = negation_scopes(s)
    if why:
        out.reject = why
        return out
    for f in nfacts:
        if _overlaps(f.start, f.end, taken):
            out.reject = "negation_overlaps_age"
            return out
    out.facts += nfacts
    taken += scopes
    for m in NEUTRAL.finditer(s):
        if not _overlaps(m.start(), m.end(), taken):
            taken.append((m.start(), m.end()))
    # 3. positive constructions, in table order; a later rule cannot reuse characters
    for rid, pred, pol, rx in POSITIVE:
        for m in rx.finditer(s):
            a, b = (m.start("x"), m.end("x")) if "x" in rx.groupindex else (m.start(), m.end())
            while b > a and s[b - 1] in " ,":
                b -= 1
            if _overlaps(a, b, taken):
                continue
            if rid in ("exert_2", "rest_1", "pos_2", "pleuritic_2"):
                if BEFORE_EXERT.search(s[max(0, a - 60):a]):
                    out.reject = f"{rid}_attached_to_another_symptom_or_to_relief"
                    return out
                if not CHEST_SYMPTOM.search(s):
                    out.reject = f"{rid}_without_a_chest_symptom"
                    return out
            kind = "pending" if pol == "pending" else "former_smoker" if rid == "smoker_former" else None
            out.facts.append(Fact(pred, pol, a, b, rid, kind=kind))
            taken.append((a, b))
            if rid == "pos_3" and not CHEST_CONTEXT_OK(s):
                out.reject = "tenderness_not_chest_wall"
                return out
            if rid in ("exert_2", "rest_1"):
                prior = list(re.finditer(r"\b(?:dyspn\w{0,4}|dyspnoe\w{0,3}|breath\w{0,6}|pain|discomfort|tightness|pressure|"
                                         r"heaviness|symptoms?|toothache)\b", s[max(0, a - 90):a], I))
                if prior and not re.fullmatch(r"pain|discomfort|tightness|pressure|heaviness|symptoms?", prior[-1].group(0), I):
                    out.reject = f"{rid}_attached_to_another_symptom"
                    return out
            if pred == "pmh(smoker)" and pol == "present" and re.search(
                    r"\b(?:quit|stopped|former|ex-?smoker|ceased|abstinent|gave up|cessation)\b", s, I):
                out.reject = "smoking_status_changed"
                return out
            if pred in (ARM_L, ARM_B) and not CHEST_RADIATION_OK(s):
                out.reject = "radiation_not_chest_pain_radiation"
                return out
            if rid == "arm_neg_1":
                # "non-radiating" / "did not radiate" negates both arm predicates, as one span
                tail = re.match(r"\s(?:to|into|down)\s(?:the\s|his\s|her\s)?(left arm|arms|both arms)\b", s[b:b + 30], I)
                if tail:
                    out.facts[-1].end = b + tail.end()
                    taken[-1] = (a, b + tail.end())
                if not (tail and tail.group(1).lower() == "left arm"):
                    out.facts.append(Fact(ARM_B, "negated", a, out.facts[-1].end, rid))
    for rx, which in ((HR_RX, "hr"), (BP_RX, "bp")):
        for m in rx.finditer(s):
            if _overlaps(m.start(), m.end(), taken):
                continue
            v = int(m.group(1))
            taken.append((m.start(), m.end()))
            if which == "hr" and v >= 100:
                out.facts.append(Fact("vital_signs(tachycardia)", "present", m.start(), m.end(), "hr_number"))
            elif which == "bp" and v < 90:
                out.facts.append(Fact("vital_signs(hypotension_with_chest_pain)", "present", m.start(), m.end(), "bp_number"))
            # a normal number states no rulebook fact; it is consumed so the residue check accepts it
    if any(f.predicate.startswith(("ecg(", "denied(")) for f in out.facts) and ECG_OVER_TIME.search(s):
        out.reject = "ecg_finding_described_over_time"
        return out
    # radiation away from the arms ("radiating to the back") is not a rulebook concept
    for m in re.finditer(rf"\bradiat\w{{0,5}}\s(?:{W}\s){{0,3}}?(?:the\s|his\s|her\s)?(?:jaw|neck|back|throat|epigastrium|"
                         rf"shoulders?|scapula|interscapular region)\b", s, I):
        if not _overlaps(m.start(), m.end(), taken) and not re.search(r"\barms?\b|\bextremit", s[m.end():m.end() + 40], I):
            taken.append((m.start(), m.end()))
    if any(f.predicate.startswith("biomarker(") for f in out.facts):
        masked = list(s)
        for f in out.facts:
            if f.predicate.startswith("biomarker("):
                for i in range(f.start, f.end):
                    masked[i] = " "
        if TROP_CHANGE.search("".join(masked)):
            out.reject = "troponin_course_outside_the_span"
            return out
    # a symptom told as *past* history ("hospitalization for unexplained chest tightness 5 years ago") is not
    # the presenting complaint the rulebook reads
    for f in out.facts:
        if f.predicate.startswith(("symptom_quality(", "associated_symptom(", "precipitator(")) and \
                PAST_EPISODE.search(s[max(0, f.start - 70):f.end + 30]):
            out.reject = "symptom_told_as_past_history"
            return out
    vit = {f.predicate for f in out.facts if f.predicate.startswith("vital_signs(") and f.polarity == "present"}
    if "vital_signs(within_normal_limits)" in vit and len(vit) > 1:
        out.reject = "normal_vitals_and_abnormal_vitals_in_one_sentence"
        return out
    # 4. residue
    rest = list(s)
    for a, b in taken:
        for i in range(a, b):
            rest[i] = " "
    residue = "".join(rest)
    hits = [name for name, rx in RESIDUE if rx.search(residue)]
    if hits:
        # a trap: a test is named with no result ("Troponin was drawn."); it carries no fact
        if not out.facts and set(hits) == {"troponin"} and ACQUIRE.search(s) and not RESULT.search(s) \
                and not re.search(r"\d", s):
            out.trap = True
            return out
        out.reject = "residual_" + hits[0]
        return out
    # an ECG named next to a non-ECG fact ("unchanged EKG with normal troponins") says something about the ECG
    # that no label carries; "ECG showed sinus tachycardia" is the exception (the rate is the finding)
    if out.facts and ECG_NOUN.search(residue) and not any(
            f.predicate.startswith(("ecg(", "denied(")) or f.predicate == "vital_signs(tachycardia)" for f in out.facts):
        out.reject = "ecg_named_without_a_labelled_ecg_fact"
        return out
    if not out.facts and ECG_NOUN.search(residue):
        if ACQUIRE.search(s) and not RESULT.search(s) and not re.search(r"\d(?!\d?-lead)", s):
            out.trap = True
            return out
        out.reject = "residual_ecg_noun"
        return out
    # 5. internal consistency of one sentence
    seen: dict[str, str] = {}
    for f in out.facts:
        if f.predicate == "unmapped":
            continue
        if seen.get(f.predicate, f.polarity) != f.polarity:
            out.reject = "self_contradictory_sentence"
            return out
        seen[f.predicate] = f.polarity
    # one predicate named twice in one clause ("nausea and four episodes of emesis"): one span over both,
    # provided nothing but ordinary words lies between them; otherwise the sentence is refused
    out.facts.sort(key=lambda f: (f.start, f.end, f.predicate))
    merged: list[Fact] = []
    for f in out.facts:
        prev = next((g for g in merged if g.predicate == f.predicate and g.polarity == f.polarity
                     and f.predicate != "unmapped"), None)
        if prev is None:
            merged.append(f)
            continue
        gap = s[prev.end:f.start]
        if prev.rule == "neg_scope" or f.rule == "neg_scope" or len(gap) > 30 or re.search(r"[.;:()]", gap) or \
                any(g is not prev and prev.end <= g.start < f.start for g in merged):
            out.reject = "predicate_stated_twice"
            return out
        prev.end = f.end
        prev.rule += "+" + f.rule
    out.facts = merged
    return out
