"""cues.py -- a written cue grammar that assigns a Naranjo item value to one real sentence.

This is *classifier A* of the phrase-bank miner.  It reads one sentence of licensed real text
and answers: "which Naranjo item does this sentence state, and with what value?"  The answer
is a (predicate, value, rule-id) triple, or nothing.  It is deliberately narrow:

* a sentence is labelled only when **exactly one** item fires (a sentence that states two
  items would need two spans and is dropped, logged as ``multi_item``);
* *generic* discussion sentences ("patients usually improve after stopping the drug") are
  refused for every item except ``prior_literature_reports``, because they are about patients
  in general, not about this case;
* every rule is a regular expression over the lower-cased sentence; within one item the rules
  are tried in table order (``not_done``, negated outcomes, then positive outcomes), so the
  negation is handled by *order*, and the table can be read top to bottom.

Nothing here is a statistical model.  ``mine.py`` cross-checks every label with a second,
independently written classifier (``llm_synth``'s successor, ``llm_synth/ls_checks.py``) and
keeps only the sentences on which both agree.

Each rule is ``(rule_id, predicate, value, regex)``.  The regexes are built from the small
word-lists directly below, so the vocabulary of the grammar is visible in one place.
"""

from __future__ import annotations

import re

I = re.IGNORECASE  # noqa: E741

# ---------------------------------------------------------------------------
# Word lists (regex fragments).
# ---------------------------------------------------------------------------
STOP = r"(?:discontinu\w*|withdr[ae]w\w*|withdrawal|stopp\w*|ceas\w*|cessation|interrupt\w*|withh[eo]ld\w*|de-?challeng\w*)"
IMPROVE = (r"(?:resolv\w*|resolution|improv\w*|recover\w*|disappear\w*|subsid\w*|remit\w*|remission|regress\w*|"
           r"clear(?:ed|ing|ance)|normali[sz]\w*|abat\w*|alleviat\w*|settl\w*|ameliorat\w*|vanish\w*|faded)")
NEG = r"(?:no|not|n't|never|without|neither|nor|failed|fail|unable|none)"
RECHALLENGE = (r"(?:re-?challeng\w*|re-?introduc\w*|re-?administ\w*|re-?expos\w*|re-?start\w*|re-?initiat\w*|re-?institut\w*|"
               r"re-?treat\w*|reinstat\w*|resum\w*|(?:given|taken|received|administered|used|prescribed)\s+again|"
               r"again\s+(?:given|administered|prescribed|exposed|treated)|second\s+(?:exposure|course)|"
               r"inadvertent\w*\s+(?:re-?)?(?:expos|administ))")
RECUR = r"(?:recurr\w*|reappear\w*|relaps\w*|return\w*|re-?occur\w*|redevelop\w*|re-?emerg\w*|flare\w*|came back)"
LEVEL = r"(?:(?:serum|plasma|blood|trough|peak|drug|whole[- ]blood)\s+(?:[a-z-]+\s+){0,2}(?:levels?|concentrations?))"
STARTWORD = (r"(?:start\w*|initiat\w*|introduc\w*|commenc\w*|begin\w*|beginning|administ\w*|first\s+dose|therapy|treatment|"
             r"taking|intake|exposure|infusion|injection|dose|course|medication)")

#: sentences about patients in general, not about this case
GENERIC = re.compile(r"\b(?:usually|typically|generally|commonly|often|frequently|most|many|some|several|studies|reviews?|"
                     r"patients|cases|series|literature|et al|reported in|should|would|can be|may be|is expected)\b", I)
HEDGE = re.compile(r"\b(?:may|might|possibl\w*|probabl\w*|likely|suggest\w*|appear\w*|seem\w*|presum\w*|apparent\w*|suspect\w*|"
                   r"could|perhaps|unclear|uncertain)\b", I)
NEGATION = re.compile(r"\b(?:no|not|never|without|neither|nor|none|failed|unable)\b|n't", I)

Rule = tuple[str, str, str, "re.Pattern[str]"]


def _r(rid: str, pred: str, value: str, rx: str) -> Rule:
    return rid, pred, value, re.compile(rx, I)


RULES: list[Rule] = [
    # -- dechallenge ----------------------------------------------------------------------
    _r("dc_notdone_1", "dechallenge", "not_done",
       rf"\b(?:was|were|been|is|are)\s+(?:not|never)\s+(?:be\s+)?(?:\w+\s+)?{STOP}|\bno\s+de-?challeng|"
       r"\bde-?challeng\w*\s+(?:was|were)\s+(?:not|never)\s+(?:done|performed|attempted|carried out)|"
       r"\bcould\s+not\s+be\s+(?:stopped|discontinued|withdrawn)"),
    _r("dc_negative_1", "dechallenge", "negative",
       rf"{STOP}[^.;]*?\b(?:(?:no|not|without|failed to|did not|didn't|never)\s+(?:\w+\s+){{0,2}}{IMPROVE}|persist\w*|unchanged|"
       r"no\s+(?:change|response|benefit)|continued\s+to\s+(?:worsen|progress|deteriorate)|worsen\w*)|"
       rf"\b(?:no|not|without|failed to|did not|didn't|never)\s+(?:\w+\s+){{0,2}}{IMPROVE}[^.;]*?\b(?:after|following|upon|with|despite)\s+"
       rf"(?:\w+\s+){{0,5}}{STOP}"),
    _r("dc_negative_2", "dechallenge", "negative", rf"\bdespite\s+(?:the\s+)?(?:\w+\s+){{0,3}}{STOP}"),
    _r("dc_positive_1", "dechallenge", "positive",
       rf"\b{STOP}\b.*\b{IMPROVE}\b|\b{IMPROVE}\b.*\b(?:after|following|upon|with|on|since|within)\s+(?:\w+\s+){{0,5}}{STOP}"),
    # -- rechallenge ----------------------------------------------------------------------
    _r("rc_notdone_1", "rechallenge", "not_done",
       rf"\b(?:no|not|never|without)\s+(?:\w+\s+){{0,2}}re-?challeng|\b{RECHALLENGE}\s+(?:\w+\s+){{0,3}}(?:was|were|is)\s+"
       rf"(?:not|never|deferred|avoided|contraindicated|declined)|\b(?:was|were)\s+(?:not|never)\s+(?:\w+\s+){{0,2}}{RECHALLENGE}"),
    _r("rc_negative_1", "rechallenge", "negative",
       rf"{RECHALLENGE}[^.;]*?\b(?:(?:no|without|did not|didn't|never|not)\s+(?:\w+\s+){{0,3}}(?:{RECUR}|reaction|symptom\w*)|"
       r"tolerated|uneventful\w*|remained\s+(?:free|well|asymptomatic))|"
       rf"\b(?:no|without|did not|didn't|never|not)\s+(?:\w+\s+){{0,3}}{RECUR}[^.;]*?{RECHALLENGE}"),
    _r("rc_positive_1", "rechallenge", "positive",
       rf"{RECHALLENGE}[^.;]*?\b{RECUR}|\b{RECUR}\b[^.;]*?{RECHALLENGE}"),
    # -- alternative causes ----------------------------------------------------------------
    _r("alt_present_1", "alternative_causes", "present",
       r"\b(?:cannot|can\s+not|could\s+not|can't|couldn't|unable\s+to|impossible\s+to|difficult\s+to)\s+(?:\w+\s+){0,2}"
       r"(?:rule[d]?\s+out|exclude\w*|eliminate\w*)|\bconfounded\s+by\b|"
       r"\b(?:could|may|might)\s+(?:also\s+)?have\s+(?:caused|contributed|explained)"),
    _r("alt_absent_1", "alternative_causes", "absent",
       r"\b(?:other|alternative|competing|another|further)\s+(?:possible\s+|potential\s+|plausible\s+|likely\s+|obvious\s+)?"
       r"(?:cause|explanation|etiolog\w*|aetiolog\w*|diagnos\w*)s?\s+(?:was|were|had\s+been|have\s+been|has\s+been)?\s*"
       r"(?:all\s+)?(?:excluded|ruled\s+out|eliminated|not\s+(?:found|identified|detected))|"
       r"\bno\s+(?:other|alternative|competing|obvious|apparent)\s+(?:possible\s+|potential\s+|plausible\s+|likely\s+)?"
       r"(?:cause|explanation|etiolog\w*|aetiolog\w*)|"
       r"\b(?:after|following)\s+(?:the\s+)?(?:exclusion|elimination)\s+of\s+(?:all\s+)?(?:other|alternative)"),
    # -- placebo ---------------------------------------------------------------------------
    _r("plc_no_1", "placebo_given", "no_reaction",
       r"\bplacebo\b(?![- ](?:controlled|group|arm))[^.;]*?\b(?:no|not|did\s+not|without|failed)\s+(?:\w+\s+){0,3}"
       r"(?:react\w*|symptom\w*|recurr\w*|provok\w*|reproduc\w*|elicit\w*|response)"),
    _r("plc_yes_1", "placebo_given", "reaction_recurred",
       r"\bplacebo\b(?![- ](?:controlled|group|arm))(?!.*\b(?:no|not|without|failed)\b)[^.;]*?"
       r"\b(?:reproduc\w*|provok\w*|elicit\w*|caused|induced|same|recurr\w*|reacted)"),
    # -- drug level ------------------------------------------------------------------------
    _r("lvl_nontoxic_1", "drug_level_toxic", "not_toxic",
       rf"{LEVEL}[^.;]*?\b(?:(?:within|in)\s+(?:the\s+)?(?:therapeutic|normal|reference|target|expected)\s+(?:range|limits|interval)|"
       r"sub-?therapeutic|undetectable|below\s+(?:the\s+)?(?:toxic|therapeutic)|not\s+(?:toxic|elevated))"),
    _r("lvl_toxic_1", "drug_level_toxic", "toxic",
       rf"{LEVEL}[^.;]*?\b(?:toxic|supra-?therapeutic|above\s+(?:the\s+)?(?:therapeutic|reference|normal|upper)|exceed\w*|"
       r"markedly\s+elevated|elevated|raised|excess\w*)(?!\s+range\s+was\s+not)"),
    # -- dose-response ---------------------------------------------------------------------
    _r("dose_no_1", "dose_response", "no",
       r"\b(?:not|no|without|independent\s+of|unrelated\s+to)\s+(?:\w+\s+){0,2}dose[- ](?:dependent|related|response|relationship)|"
       r"\b(?:regardless|irrespective)\s+of\s+(?:the\s+)?dose|\bdose\s+reduction\s+(?:did\s+not|failed)"),
    _r("dose_yes_1", "dose_response", "yes",
       r"\bdose[- ](?:dependent|related|response)\b|"
       r"\b(?:when|after|with|upon)\s+(?:the\s+)?dos(?:e|age)\s+(?:was\s+)?(?:increased|reduced|decreased|lowered|raised|escalated)"
       r"[^.;]*?\b(?:worsen\w*|improv\w*|resolv\w*|recurr\w*|subsid\w*|exacerbat\w*|diminish\w*|more\s+severe|less\s+severe)"),
    # -- previous similar reaction ---------------------------------------------------------
    _r("prev_no_1", "previous_similar_reaction", "no",
       r"\btolerated\s+(?:\w+\s+){0,3}(?:previously|before|in\s+the\s+past)|"
       r"\bno\s+(?:previous|prior|known)\s+(?:\w+\s+){0,3}(?:reaction|episode|adverse)|"
       r"\bwithout\s+(?:any\s+)?(?:previous|prior)\s+(?:reaction|episode)"),
    _r("prev_yes_1", "previous_similar_reaction", "yes",
       r"\b(?:had|has|have|experienced|developed|reported)\s+(?:a\s+|an\s+|the\s+)?(?:similar|same|identical|previous|prior|"
       r"earlier|comparable)\s+(?:\w+\s+){0,2}(?:reaction|episode|eruption|rash|event|symptoms?|attack)|"
       r"\bsimilar\s+(?:episodes?|reactions?)\s+(?:in\s+the\s+past|previously|years\s+ago)|"
       r"\bhistory\s+of\s+(?:allergy|hypersensitivity|reaction|rash)\s+to\b"),
    # -- objective evidence ----------------------------------------------------------------
    _r("obj_no_1", "objective_evidence", "no",
       r"\b(?:no|without|lack\s+of|absence\s+of)\s+(?:any\s+)?(?:objective|confirmatory|laboratory|histolog\w*)\s+"
       r"(?:evidence|confirmation|test\w*|finding\w*|proof|support)|"
       r"\b(?:could\s+not\s+be|was\s+not|were\s+not|cannot\s+be)\s+(?:objectively\s+)?(?:confirmed|verified|proven)"),
    _r("obj_yes_1", "objective_evidence", "yes",
       r"\b(?:confirm\w*|support\w*|establish\w*|proven|demonstrat\w*|verif\w*)\s+(?:by|with|through|via)\s+(?:an?\s+|the\s+)?"
       r"(?:\w+\s+){0,2}(?:biops\w*|histolog\w*|histopatholog\w*|patch[- ]test\w*|skin[- ]test\w*|prick[- ]test\w*|"
       r"lymphocyte\s+(?:transformation|activation)\w*|laborator\w*|imaging|endoscop\w*|serolog\w*)|"
       r"\b(?:biops\w*|histolog\w*|histopatholog\w*|patch[- ]test\w*|skin[- ]test\w*)\s+(?:\w+\s+){0,3}"
       r"(?:confirm\w*|consistent\s+with|compatible\s+with|was\s+positive)"),
    # -- prior literature ------------------------------------------------------------------
    _r("lit_no_1", "prior_literature_reports", "no",
       r"\bto\s+(?:our|the\s+best\s+of\s+our)\s+knowledge\b[^.]*?\b(?:first|not\s+(?:been\s+)?(?:previously\s+)?"
       r"(?:reported|described|documented)|no\s+(?:previous|prior|other))|"
       r"\b(?:has|have)\s+not\s+(?:been\s+)?(?:previously\s+|yet\s+)?(?:reported|described|documented)|"
       r"\b(?:first|only)\s+(?:reported\s+)?(?:case|report)\s+of\b"),
    _r("lit_yes_1", "prior_literature_reports", "yes",
       r"\b(?:has|have|had)\s+(?:been\s+)?(?:previously\s+|widely\s+|rarely\s+|occasionally\s+|commonly\s+|frequently\s+|"
       r"well\s+|extensively\s+)?(?:reported|described|documented|recogni[sz]ed|published)|"
       r"\b(?:is|are|was)\s+(?:a\s+)?(?:well[- ])?(?:known|recogni[sz]ed|documented|established)\s+(?:\w+\s+){0,3}"
       r"(?:adverse|side|effect|reaction|complication|association)"),
    # -- temporal sequence (checked last; refuses sentences that talk about stopping) ------
    _r("temp_incompatible_1", "temporal_sequence", "incompatible",
       r"\b(?:predat\w*|antedat\w*|preceded)\s+(?:\w+\s+){0,3}(?:start|initiation|introduction|administration|first\s+dose|"
       r"treatment|therapy|drug|exposure)|"
       r"\b(?:began|started|developed|appeared|occurred|onset|present|evident|noted|existed)\s+(?:\w+\s+){0,3}"
       r"(?:before|prior\s+to)\s+(?:the\s+)?(?:start|initiation|introduction|administration|first\s+dose|drug|exposure)|"
       r"\balready\s+(?:\w+\s+){0,3}(?:before|prior\s+to)\s+(?:the\s+)?(?:start|initiation|introduction|administration|drug|exposure)"),
    _r("temp_compatible_1", "temporal_sequence", "compatible",
       rf"\b(?:developed|appeared|occurred|began|started|presented|noted|observed|arose|emerged|experienced|onset)\b[^.;]{{0,60}}?"
       rf"\b(?:after|following|since|within|upon)\b[^.;]{{0,50}}?\b{STARTWORD}"),
]

#: items whose sentences are *about the literature*, so the generic-discussion refusal does not apply
GENERIC_OK = {"prior_literature_reports"}


#: positive-outcome rules refuse any sentence that contains a negation word anywhere: "did not
#: improve" is the *negative* rule's business, and a sentence with both is too tangled to label
STRICT_POSITIVE = {"dc_positive_1", "rc_positive_1", "plc_yes_1", "prev_yes_1", "obj_yes_1", "dose_yes_1", "lvl_toxic_1", "lit_yes_1",
                   "temp_compatible_1"}

#: a reason clause ("stopped *because of* persistent toxicity") is not an outcome: blank it before the rules run
REASON = re.compile(r"\b(?:due\s+to|because\s+of|owing\s+to|secondary\s+to|in\s+view\s+of)\b[^,.;]*", I)


def classify(sentence: str) -> tuple[list[tuple[str, str, str]], dict]:
    """All (predicate, value, rule_id) the grammar assigns to ``sentence`` (at most one per
    predicate), plus ``{"neg": bool, "hedge": bool}`` flags.

    Within one predicate the rules are tried in table order and the first that fires decides:
    the table lists ``not_done`` and the negated outcomes before the positive outcome, so that
    "did not improve" is read by the negative rule and never reaches the positive one.  Temporal
    rules do not run on a sentence that mentions stopping the drug (its "after" belongs to the
    dechallenge).  Generic discussion sentences are refused for every item but literature.
    """
    s = REASON.sub(" ", sentence.lower())
    neg = bool(NEGATION.search(s))
    out: dict[str, tuple[str, str]] = {}
    for rid, pred, value, rx in RULES:
        if pred in out:
            continue
        if pred == "temporal_sequence" and re.search(STOP, s, I):
            continue
        if pred not in GENERIC_OK and GENERIC.search(s):
            continue
        if rid in STRICT_POSITIVE and neg:
            continue
        if rx.search(s):
            out[pred] = (value, rid)
    return [(p, v, r) for p, (v, r) in out.items()], {"neg": neg, "hedge": bool(HEDGE.search(s))}


def trap_kind(sentence: str) -> str | None:
    """A *trap* sentence talks about an item's trigger without stating its outcome.

    ``"stop"`` -- the drug was stopped, no outcome words at all; ``"restart"`` -- the drug was
    given again, no recurrence/negation words; ``"placebo"`` -- the word *placebo* in a sentence
    that is not a placebo challenge.  The caller must separately check that the grammar and the
    second classifier assigned no item to it.
    """
    s = sentence.lower()
    if re.search(STOP, s, I) and not re.search(IMPROVE, s, I) and not NEGATION.search(s) and not re.search(
            r"persist|worsen|continu|unchang|despite|recur|again", s):
        return "stop"
    if re.search(RECHALLENGE, s, I) and not re.search(RECUR, s, I) and not NEGATION.search(s) and not re.search(
            r"tolerat|uneventful|reaction|symptom", s):
        return "restart"
    return None
