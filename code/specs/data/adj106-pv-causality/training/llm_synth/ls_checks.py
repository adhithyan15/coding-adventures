"""ls_checks.py -- the independent checks that decide whether a rendered case may be trusted.

The renderer (a local open-weights model, see llm.py) is *told* what each fact means, so agreement between its quote
and the spec proves nothing by itself.  These checks read the text and the quotes with
hand-written rules that share no code and no phrase bank with the renderer's instructions:

1. **Leakage scan** -- the text must not contain Naranjo / WHO-UMC / causality-category words.
2. **Item polarity classifier** -- for each Naranjo item, a keyword classifier reads only the
   quote and must return the spec's value.  It returns ``None`` when it finds no cue or finds
   cues for two different values, and either counts as a rejection (a quote that cannot be
   classified is not evidence).
3. **Not-reported scan** -- if the spec says an item is ``not_reported``, no sentence of the
   text may match that item's *mention cues*.
4. **Contradiction scan** -- for a reported item, any *other* sentence that matches the item's
   mention cues and classifies decisively to a *different* value rejects the case.
5. **PHEE-fact checks** -- names, doses, ages, sexes and the drug-event link phrase must be
   present in the quote; the text must not mix sexes or ages.

All rules are lower-case regular expressions; they are deliberately blunt.  A false rejection
costs one case out of thousands; a false acceptance puts a wrong label in training data.
The same functions run in ``ingest.py`` and, on the stored record alone, in
``verify_dataset.py``.

Calibration: ``test_llm_synth.py`` runs the classifier over every item quote of the
*template* tier (whose labels are exact by construction) and requires near-total agreement.
"""

from __future__ import annotations

import re

from llm import ALLOWED_RENDERERS

I = re.IGNORECASE  # noqa: E741  (short on purpose: the rule tables below are dense)

# ---------------------------------------------------------------------------
# 1. Leakage
# ---------------------------------------------------------------------------
LEAK_RE = re.compile(
    r"\b(?:naranjo\w*|who[- ]?umc|umc|uppsala|causality|causal\w*|probabl\w*|possibl\w*|definit\w*|doubtful|certain\w*|"
    r"unlikely|likely|unassessable|conditional\w*|likelihood|scores?|scored|scoring|scale|algorithm\w*|classif\w*|"
    r"rumack|hartwig|karch|lasagna)\b", I)


def leakage(text: str) -> list[str]:
    """Distinct leak words found (lower-cased), in order of first appearance."""
    seen: list[str] = []
    for m in LEAK_RE.finditer(text):
        w = m.group(0).lower()
        if w not in seen:
            seen.append(w)
    return seen


# ---------------------------------------------------------------------------
# 2. Item polarity classifier.  Each item: list of (value, regex, requires_regex_or_None).
#    Rules run in order; the text matched by a rule is blanked before the next rule runs, so
#    "did not improve" cannot also fire the "improve" rule.  A rule with ``requires`` only
#    counts when that second regex also matches the (unblanked) quote.
# ---------------------------------------------------------------------------
_STOP = r"(?:stopp\w*|discontinu\w*|withdr\w+|withh[eo]ld\w*|ceas\w*|interrupt\w*|suspend\w*|suspens\w*|dechalleng\w*|taper\w*|\bheld\b)"

#: words that follow "no ..." and would otherwise fire the opposite rule ("no objective TEST could CONFIRM ...")
_OBJ_TRAIL = (r"(?:\s+(?:and |or )?(?:tests?|testing|evidence|findings?|investigations?|results?|studies|confirmation|abnormalit\w+|"
              r"biops\w*|imaging|histolog\w*|data|laboratory))*(?:\s+could(?: not)? (?:confirm|verify|document|corroborate|substantiate|demonstrate)\w*)?")
_ALT_TRAIL = r"(?:\s+(?:other|alternative|plausible|obvious|competing|identifiable|apparent|likely|explanations?|causes?|aetiolog\w*|etiolog\w*|reason))*"
_LIT_TRAIL = r"(?:\s+(?:previous|prior|published|earlier|reports?|literature|cases?|documentation|descriptions?|mention|record\w*))*"
_PREV_TRAIL = (r"(?:\s+(?:of|to|with|a|an|the|any|this|these|or|and|related|similar|same|reaction|reactions|episodes?|exposures?|drugs?|"
               r"history|previous|prior|earlier|adverse))*")
_PLC_TRAIL = r"(?:\s+(?:occurred|developed|appeared|recurred|followed|resulted|was seen|was observed|was noted))?"

_RULES: dict[str, list[tuple[str, str, str | None]]] = {
    "temporal_sequence": [
        ("incompatible", r"\b(?:before|prior to|preceded|preceding|predat\w*|antedat\w*|pre-?existing|long before|"
                         r"already (?:present|evident|symptomatic|had|been|established))\b", None),
        ("compatible", r"\b(?:after|following|followed|follows|since|subsequent\w*|within|upon|once|shortly|"
                       r"(?:days?|weeks?|months?|hours?) into)\b", None),
    ],
    "dechallenge": [
        ("negative", r"\bpersist\w*|\bno (?:improvement|resolution|change|improve\w*|recovery|benefit|response|alteration|reduction|remission)\b|"
                     r"\bunchanged\b|\bdid not (?:improve|resolve|abate|subside|alter|change|settle|remit|respond|regress|diminish)\b|"
                     r"\bfailed to (?:improve|resolve|abate|subside|settle)\b|\bnot (?:improved|resolved)\b|"
                     r"\bremained (?:unchanged|present|severe|unaltered|symptomatic)\b|\bcontinued (?:despite|unabated|to (?:worsen|progress|deteriorate))\b|"
                     r"\bdespite (?:the )?" + _STOP + r"|\bwithout (?:any )?(?:improvement|resolution|benefit)\b|"
                     r"\bworsened (?:despite|after)\b|\bstill present\b|\bunabated\b", None),
        ("not_done", r"\bnot (?:been |be )?(?:stopped|withdrawn|discontinued|interrupted|suspended|held|ceased)\b|"
                     r"\bdechalleng\w* (?:was |were )?(?:not|never|deferred)\b|\bno dechalleng\w*|"
                     r"\bcould not be (?:stopped|withdrawn|discontinued|interrupted)\b|\b(?:was|were|been|remained) (?:continued|maintained)\b|"
                     r"\bremained on\b|\bkept on\b|\bcontinued (?:unchanged|at|on|the)\b|\b(?:continued|maintained) throughout\b|"
                     r"\bwithout (?:interruption|stopping|withdrawal|discontinuation)\b|"
                     r"\bcontinu(?:ed|ing) (?:the|this) (?:drug|medication|treatment|therapy)\b", None),
        ("positive", r"\b(?:resolv\w*|improv\w*|subsid\w*|recover\w*|abat\w*|disappear\w*|settl\w*|remit\w*|remission|clear\w*|"
                     r"normali[sz]\w*|regress\w*|revers\w*|faded|better|vanish\w*|alleviat\w*|diminish\w*|lessen\w*|ameliorat\w*|"
                     r"free of)\b", _STOP),
    ],
    "rechallenge": [
        ("negative", r"\bwithout (?:any )?(?:recurrence|reaction|relapse|problems?|incident|adverse|symptoms?|reappearance|recurrent)\b|"
                     r"\bno (?:recurrence|relapse|reaction|further|return|reappearance|symptoms|adverse)\b|"
                     r"\bdid not (?:recur|reappear|return|relapse|reproduce|develop|cause|provoke|occur|trigger|redevelop|re-?emerge)\b|"
                     r"\bnot (?:recur|reappear|provoke|reproduce)\w*|\btolerated\b|"
                     r"\bremained (?:free|well|asymptomatic|symptom-free|stable)\b|\buneventful\b|\bfailed to (?:reproduce|provoke|elicit)\b|"
                     r"\bfree of\b", None),
        ("not_done", r"\bnot (?:been |be )?(?:attempted|performed|undertaken|done|restarted|re-?introduced|resumed|given again|"
                     r"re-?administered|re-?exposed|repeated|re-?challenged|considered|advisable|appropriate)\b|"
                     r"\bno (?:rechalleng\w*|re-?challeng\w*|re-?exposure|re-?introduction|further (?:exposure|dose|doses|administration)|attempt)\b|"
                     r"\bavoided\b|\bdeliberately\b|\bdeclined\b|\bcontraindicated\b|\bnever (?:been )?(?:given|restarted|re-?exposed|re-?introduced|resumed)\b|"
                     r"\brechalleng\w* (?:was |were )?(?:not|deferred|avoided|withheld)\b|\bpermanently (?:stopped|discontinued|withdrawn|avoided)\b", None),
        ("positive", r"\b(?:recurr\w*|reappear\w*|returned|relaps\w*|reproduc\w*|redevelop\w*|re-?emerg\w*|re-?occur\w*|came back|flared|"
                     r"developed again|again developed|same (?:symptoms|reaction|rash|picture|findings)|repeat\w*|came on again|recrudesc\w*)\b", None),
    ],
    "alternative_causes": [
        ("present", r"\b(?:could not|cannot|can not|can't|couldn't|not|never|unable to|impossible to|difficult to) (?:be |been |have been )?"
                    r"(?:fully |completely |entirely |totally |definitively |reliably |confidently |wholly )?"
                    r"(?:excluded|ruled out|eliminated|dismissed|discounted)\b", None),
        ("absent", r"\b(?:ruled out|excluded|eliminated)\b|\bno (?:other|alternative|obvious|competing|plausible|identifiable|evidence of|"
                   r"underlying|further|apparent|additional|likely|convincing|clear)\b" + _ALT_TRAIL + r"|"
                   r"\b(?:did|does|do) not (?:reveal|identify|uncover|show|find|disclose|suggest|demonstrate|yield)\b|"
                   r"\b(?:revealed|identified|found|showed|disclosed|uncovered|yielded) (?:no|nothing)\b|\bunrevealing\b|\bnegative\b|"
                   r"\bnothing else\b|\bfailed to (?:identify|reveal|find|uncover)\b|\bnon-?contributory\b|"
                   r"\bwithout (?:any )?(?:other|alternative|competing|obvious)\b|\bunremarkable\b", None),
        ("present", r"\bcould (?:also|well|have|plausibly|equally)\b|\bmay (?:also|well|have|equally)\b|\bmight\b|\bequally\b|\bby itself\b|"
                    r"\bon its own\b|\bcontribut\w*|\bcoexist\w*|\bsuperimposed\b|\bconfound\w*|\bplausible\b|"
                    r"\bat least in part\b|\balternative (?:explanation|cause|aetiology|etiology|diagnosis)s? "
                    r"(?:was|were|is|remained|include\w*|could|cannot)\b|"
                    r"\balso (?:had|has|suffered|developed|presented with|experienced|diagnosed|found)\b|\bcompeting\b", None),
    ],
    "placebo_given": [
        ("no_reaction", r"\bno (?:reaction|symptoms?|recurrence|response|effect|rash|change|adverse|reappearance)\b" + _PLC_TRAIL + r"|"
                        r"\bdid not (?:provoke|cause|produce|reproduce|trigger|elicit|recur|induce|precipitate|reappear|lead)\b|"
                        r"\bwithout (?:any )?(?:reaction|symptoms?|recurrence|response|effect|incident)\b|"
                        r"\bremained (?:free|well|asymptomatic|symptom-free|stable)\b|\btolerated\b|\buneventful\b|\bnothing\b|"
                        r"\bfailed to (?:provoke|reproduce|elicit|induce)\b|\bnegative\b|\bnot (?:reproduce|provoke|recur)\w*|"
                        r"\bwas not (?:reproduced|provoked|elicited|triggered|induced)\b", r"placebo|sham|dummy|saline|inert"),
        ("reaction_recurred", r"\b(?:recurr\w*|reappear\w*|reproduc\w*|provok\w*|trigger\w*|induc\w*|elicit\w*|precipitat\w*|caused|"
                              r"produced|developed|returned|occurred|appeared|same|flared|experienced)\b", r"placebo|sham|dummy|saline|inert"),
    ],
    "drug_level_toxic": [
        ("not_toxic", r"\bnot (?:been )?(?:in the )?(?:toxic|elevated|raised|high|supratherapeutic|excessive|above|exceed\w*|increased)\b|"
                      r"\bnon-?toxic\b|\bwithin (?:the )?(?:\w+ ){0,2}(?:therapeutic|target|reference|normal|expected|usual|accepted|desired|recommended)\b|"
                      r"\bbelow (?:the )?(?:\w+ ){0,2}(?:toxic|therapeutic|threshold)\b|\bsub-?therapeutic\b|\bnormal\b|"
                      r"\b(?:was|were) therapeutic\b|\bin the therapeutic\b|\bundetectable\b|\bno (?:evidence of )?(?:toxic\w*|accumulation)\b|"
                      r"\bunremarkable\b", None),
        ("toxic", r"\btoxic\w*|\bsupra-?therapeutic\b|\babove (?:the )?(?:\w+ ){0,2}(?:therapeutic|reference|target|usual|toxic|normal|upper|expected|accepted)\b|"
                  r"\bexceed\w*|\belevated\b|\braised\b|\bhigh\b|\bexcess\w*|\bover the\b|\bsupranormal\b|\bhigher than\b|\bin excess\b", None),
    ],
    "dose_response": [
        ("no", r"\bno (?:dose|difference|relationship|association|correlation|change|effect|clear|apparent|influence|impact)\b|"
               r"\bindependent of\b|\bregardless of\b|\birrespective of\b|\bunaffected\b|\bunrelated to\b|"
               r"\bdid not (?:change|vary|alter|differ|worsen|improve|lessen|affect|influence|modify|diminish)\b|"
               r"\bnot (?:dose[- ]?(?:dependent|related|response)|related to (?:the )?dos\w*|dependent|influenced|affected|altered|modified)\b|"
               r"\b(?:remained|stayed) (?:unchanged|the same|constant|stable)\b|\bwithout (?:any )?(?:change|effect|difference|benefit)\b|"
               r"\bunchanged\b", r"\bdos(?:e|es|age|ing)\b|\btitrat\w*"),
        ("yes", r"\bworsen\w*|\bexacerbat\w*|\bseverity\b|\bintensif\w*|\bincreas\w*|\bimprov\w*|\blessen\w*|\bdiminish\w*|\breduc\w*|"
                r"\bless severe\b|\bmore severe\b|\bdose-?(?:dependent|related|response)\b|\bproportional\b|\bdecreas\w*|\bmilder\b|"
                r"\bgreater\b|\bhigher\b|\blower\b|\bescalat\w*|\bsubsid\w*|\bresolv\w*|\bsettled\b", r"\bdos(?:e|es|age|ing)\b|\btitrat\w*"),
    ],
    "previous_similar_reaction": [
        ("no", r"\bno (?:previous|prior|history|similar|earlier|past|known|documented|record)\b" + _PREV_TRAIL + r"|"
               r"\bnever (?:had|experienced|reacted|developed|suffered|before)\b|\btolerated\b|"
               r"\bwithout (?:any )?(?:previous|prior|reaction|problems?|incident|adverse|similar)\b|"
               r"\b(?:had|has) not (?:had|experienced|reacted|developed|suffered)\b|\bdenied\b|"
               r"\bfirst (?:exposure|time|course|episode|ever)\b|\buneventful\b|\bno (?:adverse )?reaction\b", None),
        ("yes", r"\b(?:similar|identical|comparable|analogous|same (?:reaction|symptoms|rash|episode|event|adverse|manifestation\w*)|"
                r"previous\w* (?:reaction|episode|exposure|course|adverse)|prior (?:reaction|episode|exposure|course|adverse)|"
                r"earlier (?:reaction|episode|exposure|course|adverse)|(?:reaction|episode|exposure|course|rash|event)\w* "
                r"(?:years?|months?|weeks?) ago|history of (?:\w+ ){0,3}(?:reaction|episode|rash|allerg\w*|hypersensitiv\w*|intolerance)|"
                r"cross-react\w*|allerg\w*|hypersensitiv\w*|on a previous (?:occasion|course)|(?:years?|months?) (?:earlier|previously|ago)|"
                r"had (?:previously|already) (?:experienced|developed|suffered|reacted|had))\b", None),
    ],
    "objective_evidence": [
        ("no", r"\bno (?:objective|confirmatory|laboratory|test|investigation|biops\w*|histolog\w*|imaging|measurable|abnormal\w*|"
               r"supporting|corroborat\w*|further|specific|definitive|diagnostic)\b" + _OBJ_TRAIL + r"|"
               r"\bwithout (?:any )?(?:objective|confirmatory|laboratory|test|biops\w*|imaging|measurable|supporting|corroborat\w*|histolog\w*)\b"
               + _OBJ_TRAIL + r"|"
               r"\b(?:based|relied|rested|resting|relying) (?:solely|only|entirely|purely|exclusively|on) (?:\w+ ){0,2}"
               r"(?:symptoms?|clinical|history|patient|subjective|self)\b|\bpurely clinical\b|\bclinical (?:diagnosis|impression) only\b|"
               r"\bsubjective\b|\bcould not be (?:confirmed|verified|documented|corroborated|substantiated|objectively)\b|"
               r"\bnot (?:been )?(?:objectively )?(?:confirmed|documented|verified|corroborated|substantiated|supported|demonstrated)\b|"
               r"\bunable to (?:confirm|verify|document|corroborate|substantiate)\b|\bsymptoms alone\b|\bself-?report\w*|\bnon-?diagnostic\b", None),
        ("yes", r"\bconfirm\w*|\bbiops\w*|\bhistolog\w*|\bpatholog\w*|\bimaging\b|\bultraso\w*|\becho\w*|\becg\b|\bekg\b|\beeg\b|\bct\b|\bmri\b|"
                r"\bx-?ray\b|\bradiograph\w*|\bendoscop\w*|\blaborator\w*|\bculture\w*|\bmeasur\w*|\bdocument\w*|\bshowed\b|\brevealed\b|"
                r"\bdemonstrat\w*|\bobjective\w*|\bassay\w*|\btest\w*|\binvestigation\w*|\bexamination\b|\bsupport\w*|\bcorroborat\w*|"
                r"\bverified\b|\bevidenced\b|\bproven\b|\bdiagnos\w*|\bscan\b|\blevels?\b|\bcount\b|\babnormal\w*|\belevated\b|\bprolonged\b|\bqtc\b", None),
    ],
    "prior_literature_reports": [
        ("no", r"\bno (?:previous|prior|published|earlier|other|similar|literature|reports?|case|documented|mention|record)\b" + _LIT_TRAIL + r"|"
               r"\b(?:not|never) (?:been )?(?:previously |yet |before )?(?:reported|described|documented|published|recogni[sz]ed|noted|observed|mentioned)\b|"
               r"\bfirst (?:report|case|description|documented|published)\b|\bnovel\b|\bunreported\b|"
               r"\b(?:literature|database|pubmed|medline) search\w* (?:\w+ )?(?:found|revealed|identified|yielded|showed) no\b" + _LIT_TRAIL + r"|"
               r"\bto our knowledge\b(?=[^.]*\b(?:not|no|never|first)\b)|\b(?:found|identified) no\b" + _LIT_TRAIL + r"|"
               r"\bwithout (?:any )?(?:previous|prior|published)\b|\bunrecogni[sz]ed\b|\bundocumented\b|"
               r"\bnot (?:listed|mentioned|known)\b|\bnot a (?:known|recogni[sz]ed)\b|\bnot (?:a )?(?:well[- ])?(?:known|recogni[sz]ed)\b", None),
        ("yes", r"\bliterature\b|\bpublished\b|\breports?\b|\breported\b|\bdescribed\b|\bdocumented\b|\brecogni[sz]ed\b|\bwell[- ]known\b|"
                r"\bknown (?:adverse|side|effect|complication|reaction|association|risk|rare)\w*|\bcase reports?\b|\bseries\b|\bpubmed\b|"
                r"\bmedline\b|\bsummary of product\b|\bproduct (?:label|information)\b|\bpackage insert\b|"
                r"\bestablished (?:adverse|side|effect|association|risk)\w*|\bhas been (?:seen|observed|noted)\b|\bpreviously\b|\bassociation\b", None),
    ],
}
_COMPILED = {k: [(v, re.compile(rx, I), re.compile(req, I) if req else None) for v, rx, req in rules]
             for k, rules in _RULES.items()}
ITEMS = tuple(_RULES)


def classify_item(pred: str, quote: str) -> tuple[str | None, str]:
    """``(value, note)``: the one value the quote supports, or ``(None, 'no_cue')`` /
    ``(None, 'ambiguous:a,b')``."""
    rest = quote
    found: list[str] = []
    for value, rx, req in _COMPILED[pred]:
        if not rx.search(rest):
            continue
        if req is not None and not req.search(quote):
            continue
        if value not in found:
            found.append(value)
        rest = rx.sub(" ", rest)
    if not found:
        return None, "no_cue"
    if len(found) > 1:
        return None, "ambiguous:" + ",".join(found)
    return found[0], "ok"


# ---------------------------------------------------------------------------
# 3/4. Mention cues: sentences that talk about an item at all (narrower than the classifier).
# ---------------------------------------------------------------------------
_NR_SRC: dict[str, str] = {
    "temporal_sequence": (
        r"\b(?:after|following) (?:starting|start of|initiat\w*|taking|beginning|commenc\w*|the (?:first|start|initiation|introduction)|\d|"
        r"an? (?:\w+ )?(?:week|day|month|hour)|(?:\w+ ){0,2}(?:days?|weeks?|months?|hours?)|treatment|therapy|administration|exposure|the drug)\b|"
        r"\bbefore (?:starting|initiat\w*|taking|beginning|commenc\w*|the (?:first|start|drug)|treatment|therapy|exposure)\b|"
        r"\bprior to (?:starting|initiat\w*|taking|beginning|treatment|therapy|exposure|the (?:first|start|drug))\b|"
        r"\bsince (?:starting|initiat\w*|beginning|the (?:first|start)|treatment)\b|\bonset\b|"
        r"\b(?:days?|weeks?|months?|hours?) (?:after|into|following|later)\b|\bpredat\w*|\bpreceded\b|\btime course\b|\btiming\b|"
        r"\btemporal\w*|\bwithin (?:\d+|a few|several|the first) (?:\w+ )?(?:hours?|days?|weeks?|months?)\b|\bsoon after\b|"
        r"\bshortly (?:after|following|before)\b|\bsubsequent(?:ly)? to\b|\bonly after\b"),
    "dechallenge": _STOP + r"|\b(?:resolv|subsid|improv|recover|abat|remitt|persist)\w*|\bresolution\b",
    "rechallenge": (r"\b(?:rechalleng\w*|re-challeng\w*|re-?start\w*|re-?introduc\w*|re-?administ\w*|re-?expos\w*|re-?initiat\w*|"
                    r"resum\w*|again|recurr\w*|reappear\w*|relaps\w*|second (?:course|exposure|trial|dose)|repeat\w*)\b"),
    "alternative_causes": (r"\b(?:alternative|other (?:causes?|explanations?|etiolog\w*|aetiolog\w*|diagnos\w*)|excluded|ruled out|rule out|"
                           r"work-?up|differential|confound\w*|aetiolog\w*|etiolog\w*|screen\w*)\b"),
    "placebo_given": r"\b(?:placebo|sham|dummy|saline challenge)\b",
    "drug_level_toxic": (r"\b(?:(?:serum|plasma|blood|trough|peak|drug) (?:levels?|concentrations?)|concentrations?|ng/ml|mcg/ml|"
                         r"mg/l|therapeutic drug monitoring|supra-?therapeutic|therapeutic range|toxic (?:range|levels?))\b"),
    "dose_response": (r"\b(?:dose-(?:dependent|response|related)|dose (?:increase|reduction|escalation|adjustment|change)|"
                      r"(?:increas|reduc|decreas|lower|rais|halv|doubl)\w* (?:the |his |her )?dose|titrat\w*|dose was (?:increased|reduced|lowered|raised|halved|doubled))\b"),
    "previous_similar_reaction": (r"\b(?:previous\w* (?:episode|reaction|exposure|course|adverse|similar)|similar (?:reaction|episode|symptoms|event)|"
                                  r"same reaction|history of (?:a )?(?:similar|reaction|allerg\w*|adverse)|earlier (?:episode|course|exposure|reaction)|"
                                  r"prior (?:episode|reaction|exposure|course)|tolerated|years ago|first exposure|allerg\w*|hypersensitiv\w*|"
                                  r"had received (?:this|the) (?:drug|medication))\b"),
    "objective_evidence": (r"\b(?:biops\w*|histolog\w*|patholog\w*|imaging|ultrasonograph\w*|ultrasound|echocardiogra\w*|ecg|ekg|"
                           r"electrocardio\w*|eeg|ct|mri|radiograph\w*|x-ray|endoscop\w*|laborator\w*|serolog\w*|blood (?:tests?|counts?|work)|"
                           r"objective\w*|confirm\w*|cultures?|patch test\w*|bilirubin|creatinine|transaminase\w*|alt|ast|platelets?|neutrophil\w*|"
                           r"eosinophil\w*|haemoglobin|hemoglobin|potassium|sodium|qtc|troponin|inr|crp|tests?|tested|testing|investigations?)\b"),
    "prior_literature_reports": (r"\b(?:literature|published|reports? (?:of|have|has|in)|previously (?:reported|described|documented)|case reports?|"
                                 r"pubmed|medline|reported (?:in|before)|documented (?:in|previously)|well-?known (?:adverse|effect|side)|"
                                 r"recogni[sz]ed|product label|summary of product|known (?:adverse|side effect|complication)|side effect of|"
                                 r"has been (?:described|reported|observed)|to our knowledge)\b"),
}
NR_CUES = {k: re.compile(v, I) for k, v in _NR_SRC.items()}
#: sentence-level contradiction scan skips items whose cue words are too common in ordinary prose
CONTRADICTION_SCAN = ("dechallenge", "rechallenge", "alternative_causes", "placebo_given", "drug_level_toxic", "dose_response",
                      "objective_evidence", "prior_literature_reports")
_SENT_SPLIT = re.compile(r"(?<=[.;!?])\s+|\n+")


def sentences(text: str) -> list[str]:
    return [s for s in _SENT_SPLIT.split(text) if s.strip()]


# ---------------------------------------------------------------------------
# 5. PHEE-fact checks
# ---------------------------------------------------------------------------
MALE_NOUN = re.compile(r"\b(?:man|male|boy|gentleman)\b", I)
FEMALE_NOUN = re.compile(r"\b(?:woman|female|girl|lady)\b", I)
MALE_ANY = re.compile(r"\b(?:man|male|boy|gentleman|he|his|him|himself|mr)\b", I)
FEMALE_ANY = re.compile(r"\b(?:woman|female|girl|lady|she|her|hers|herself|mrs|ms)\b", I)
AGE_RE = re.compile(r"\b(\d{1,3})[- ](?:years?|yrs?)[- ]old\b|\bage[sd]? (\d{1,3})\b|\b(\d{1,3}) years of age\b", I)
LINK_YES = re.compile(r"attribut|due to|induced|caused|secondary to|related to|associated|thought|considered|suspected|result of|"
                      r"resulting from|consequence|responsible|implicated|culprit|blamed|linked|ascribed|following", I)
LINK_NO = re.compile(r"\bnot (?:related|attributed|due|caused|secondary|associated|considered|thought|believed|felt|linked)\b|\bunrelated\b|"
                     r"\bno (?:relation|link|connection)\b|\bindependent of\b|\bexcluded\b|\bruled out\b|\bcoincid\w*|\bnot (?:the )?(?:cause|result)\b", I)
MAX_QUOTE_CHARS = 240


# Every check in this file is an ASCII-word regex.  A zero-width space ("disc\u200bontinued"), a
# bidi override or a Cyrillic look-alike letter would hide a word from all of them while a human
# (and a tokenizer) still reads it, so a renderer could state a "not reported" item, or leak a
# causality word, and be accepted with a gold label the text contradicts.  The prompt asks for
# plain ASCII and every spec literal is ASCII, so the gate is simply: printable ASCII plus
# newline and tab, nothing else.  Checked on the text and on every quote.
_ALLOWED_CHARS = frozenset(chr(c) for c in range(0x20, 0x7F)) | {"\n", "\t"}


def charset_problems(text: str, facts: list[dict]) -> list[str]:
    """Reject anything that is not printable ASCII (plus newline and tab) in text or quotes."""
    out: list[str] = []
    if not set(text) <= _ALLOWED_CHARS:
        out.append("non_ascii_or_control_in_text")
    for f in facts:
        q = f.get("quote")
        if type(q) is str and not set(q) <= _ALLOWED_CHARS:
            out.append(f"non_ascii_or_control_in_quote:{f.get('id')}")
    return out


def content_problems(text: str, facts: list[dict], not_reported: list[str], must_contain: dict[str, str],
                     patient: dict) -> list[str]:
    """All content-level problems for one candidate record (empty list = clean).

    ``facts`` are record-schema facts (with ``quote``).  ``not_reported`` is the list of item
    predicates the spec says the text must stay silent about.  ``must_contain`` maps a fact id
    to a literal the quote must contain (case-insensitive).  ``patient`` is ``{"age": int, "sex": str}``.
    """
    out: list[str] = []
    for w in leakage(text):
        out.append(f"leak:{w}")
    by_pred: dict[str, dict] = {}
    for f in facts:
        q = f["quote"]
        p = f["predicate"]
        fid = f["id"]
        if len(q) > MAX_QUOTE_CHARS:
            out.append(f"quote_too_long:{fid}")
        lit = must_contain.get(fid)
        if lit is not None and lit.lower() not in q.lower():
            out.append(f"quote_missing_literal:{fid}:{p}")
        if p in ITEMS:
            by_pred[p] = f
            got, note = classify_item(p, q)
            if got != f["value"]:
                out.append(f"quote_contradicts_value:{fid}:{p}:spec={f['value']}:got={got or note}")
        elif p == "drug_ae_link":
            if f["polarity"] == "negated":
                if not LINK_NO.search(q):
                    out.append(f"link_quote_not_negated:{fid}")
            elif LINK_NO.search(q) or not LINK_YES.search(q):
                out.append(f"link_quote_not_attributing:{fid}")
        elif p == "subject_age":
            if not re.search(rf"\b{patient['age']}\b", q):
                out.append(f"age_quote_wrong:{fid}")
        elif p == "subject_sex":
            want, other = (MALE_NOUN, FEMALE_NOUN) if patient["sex"] == "male" else (FEMALE_NOUN, MALE_NOUN)
            if not want.search(q) or other.search(q):
                out.append(f"sex_quote_wrong:{fid}")
    # the text as a whole: silent on not_reported items, and consistent about the patient
    sents = sentences(text)
    for p in not_reported:
        m = next((NR_CUES[p].search(s) for s in sents if NR_CUES[p].search(s)), None)
        if m:
            out.append(f"not_reported_mentioned:{p}:{m.group(0).lower()!r}")
    for p, f in by_pred.items():
        if p not in CONTRADICTION_SCAN:
            continue
        for s in sents:
            if f["quote"] in s or not NR_CUES[p].search(s):
                continue
            got, _ = classify_item(p, s)
            if got is not None and got != f["value"]:
                out.append(f"text_contradicts:{p}:spec={f['value']}:got={got}")
                break
    wrong_sex = FEMALE_ANY if patient["sex"] == "male" else MALE_ANY
    if wrong_sex.search(text):
        out.append(f"sex_inconsistent:{wrong_sex.search(text).group(0).lower()}")
    ages = {int(next(g for g in m.groups() if g)) for m in AGE_RE.finditer(text)}
    if ages - {patient["age"]}:
        out.append(f"age_inconsistent:{sorted(ages - {patient['age']})}")
    return out


# ---------------------------------------------------------------------------
# Tier-level checks that need only the stored record (shared with verify_dataset.py)
# ---------------------------------------------------------------------------
_HEX64 = re.compile(r"[0-9a-f]{64}")


def _split_of(spec_id: str) -> str:
    import hashlib

    h = int(hashlib.sha256(spec_id.encode("utf-8")).hexdigest()[:8], 16) % 100
    return "train" if h < 80 else "validation" if h < 90 else "test"


def record_problems(r: dict) -> list[str]:
    """Everything that can be re-checked on a ``llm_synth`` record alone (no spec file needed).

    Provenance shape, the sha256-bound split, ``not_reported`` bookkeeping, the content checks
    above re-run on the stored text and quotes, and the gold re-derived from the stored facts.
    """
    import sys
    from pathlib import Path

    sys.path.insert(0, str(Path(__file__).resolve().parent.parent.parent / "rulebook"))
    import naranjo

    out: list[str] = []
    prov, meta = r.get("provenance"), r.get("meta")
    if not isinstance(prov, dict) or not isinstance(meta, dict):
        return ["provenance_or_meta_missing"]
    rid = r.get("id")
    if type(rid) is not str or not rid.startswith("ls-"):
        out.append("id_prefix")
    if r.get("tier") != "llm_synth":
        out.append("tier")
    if prov.get("spec_id") != rid:
        out.append("provenance_spec_id")
    if prov.get("renderer_model") not in ALLOWED_RENDERERS:  # local open-weights teachers only; never a cloud or Claude model
        out.append("provenance_renderer_model")
    for k in ("prompt_sha256", "spec_sha256", "raw_output_sha256"):
        if type(prov.get(k)) is not str or not _HEX64.fullmatch(prov[k]):
            out.append(f"provenance_{k}")
    if type(rid) is str and r.get("split") != _split_of(rid):
        out.append("split_not_bound_to_spec_id")
    nr, patient, must = meta.get("not_reported"), meta.get("patient"), meta.get("must_contain")
    if (not isinstance(nr, list) or not all(p in ITEMS for p in nr) or not isinstance(patient, dict)
            or type(patient.get("age")) is not int or patient.get("sex") not in ("male", "female") or not isinstance(must, dict)):
        return out + ["meta_shape"]
    facts = r.get("facts")
    if not isinstance(facts, list) or not all(isinstance(f, dict) and type(f.get("quote")) is str for f in facts):
        return out + ["facts_shape"]
    if {f.get("predicate") for f in facts} & set(nr):
        out.append("not_reported_item_has_a_fact")
    text = r.get("text", "")
    if type(text) is not str:
        return out + ["text_shape"]
    out += charset_problems(text, facts)
    out += content_problems(text, facts, nr, must, patient)
    try:
        g = naranjo.assess_naranjo(facts)
        w = naranjo.assess_who_umc(facts)
        stored = meta.get("gold", {})
        if stored.get("naranjo") != g or stored.get("who_umc") != w:
            out.append("gold_not_recomputable")
    except (KeyError, TypeError, AttributeError):
        out.append("gold_not_recomputable")
    return out
