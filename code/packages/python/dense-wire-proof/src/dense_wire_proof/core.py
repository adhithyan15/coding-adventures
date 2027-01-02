"""Native ADJ proof boundary for the controlled dense wire."""

import json
import unicodedata
from collections import defaultdict
from dataclasses import dataclass
from itertools import combinations
from typing import Protocol

OWNERS = ("symptom", "neuro", "measurement", "timeline")
ORDINARY = ("present", "absent", "uncertain")
FIELDS = {
    b"sw": ("symptom", "sweating", ORDINARY),
    b"dy": ("symptom", "dyspnea", ORDINARY),
    b"cp": ("symptom", "chest_pressure", ORDINARY),
    b"cf": ("symptom", "confusion", ORDINARY),
    b"uw": ("neuro", "unilateral_weakness", ORDINARY),
    b"sc": ("neuro", "speech_change", ORDINARY),
    b"gl": ("measurement", "glucose", ("low", "not_low", "uncertain")),
    b"ec": ("measurement", "ecg", ("concerning", "nonconcerning", "uncertain")),
    b"so": ("timeline", "sudden_onset", ORDINARY),
    b"kw": ("timeline", "last_known_well", ORDINARY),
}
STATE_CODES = (b"+", b"-", b"?")
FIELD_NAMES = frozenset(t[1] for t in FIELDS.values())
STATE_NAMES = frozenset(state for _, _, states in FIELDS.values() for state in states)
SOURCE = {b"!": "report_opcode", b"~": "reference_opcode", b"#": "question_opcode"}
EXPECTED_QUERIES = frozenset(
    {
        "assertion",
        "current_report",
        "excluded_source",
        "eligible",
        "conflicting_sites",
        "explicit_uncertainty",
        "cross_owner_evidence",
        "accepted_prediction",
        "rejected_prediction",
    }
)
Span = tuple[int, int]


class NativeExecutor(Protocol):
    """A consumer-bound capability limited to evaluating one ADJ program.

    The identifier is selected explicitly by the application. The proof package
    never resolves it through PATH and never opens a process or a file itself.
    """

    def __call__(self, native_executable: str, program: str, /) -> bytes | str:
        """Return the native JSON receipt for one complete program."""
        ...


@dataclass(frozen=True)
class Target:
    span: Span
    subject: Span
    encounter: Span


@dataclass(frozen=True)
class Cell:
    span: Span
    field: Span
    state: Span
    literal: Span


@dataclass(frozen=True)
class Frame:
    span: Span
    heading: Span
    role: Span
    subject: Span
    encounter: Span
    cells: tuple[Cell, ...]


@dataclass(frozen=True)
class Prediction:
    span: Span
    owner: str
    field: str
    value: str


def _span(source, value):
    if (
        not isinstance(value, (list, tuple))
        or len(value) != 2
        or any(type(k) is not int for k in value)
    ):
        raise ValueError("A wire witness must be a pair of integer byte offsets")
    a, b = value
    if not 0 <= a < b <= len(source):
        raise ValueError("A wire witness escaped the original input")
    source[a:b].decode("utf-8")
    return a, b


def _key(raw):
    letters = raw.decode("utf-8")
    if not 1 <= len(raw) <= 16 or unicodedata.category(letters[0])[0] not in "LN":
        raise ValueError("A dense-wire identity must begin with a letter or number")
    if any(unicodedata.category(c)[0] not in "LMN" and c not in "_-" for c in letters[1:]):
        raise ValueError("A dense-wire identity contains a disallowed character")


def _literal(raw, limit):
    letters = raw.decode("utf-8")
    if not 1 <= len(raw) <= limit or letters[0].isspace() or letters[-1].isspace():
        raise ValueError("A wire literal is empty, overlong or untrimmed")
    if any(
        c in "[]|"
        or (unicodedata.category(c)[0] not in "LMNPS" and unicodedata.category(c) != "Zs")
        for c in letters
    ):
        raise ValueError("A wire literal contains a reserved or disallowed character")


def _line_spans(source):
    # Byte scanning validates the supplied outer boundaries without deciding source authority.
    chunks = source.split(b"\n")
    if chunks[-1] == b"":
        chunks.pop()
    result = []
    start = 0
    for chunk in chunks:
        if not chunk:
            raise ValueError("Blank lines are outside the dense-wire grammar")
        result.append((start, start + len(chunk)))
        start += len(chunk) + 1
    if result and source[result[0][0] : result[0][0] + 1] == b";":
        a, b = result.pop(0)
        _literal(source[a + 1 : b], 48)
    if not result:
        raise ValueError("The required dense-wire target is absent")
    return result


def _slice(raw, span):
    return raw[slice(*span)]


def _ids(raw, extent, subject, encounter):
    a, b = extent
    if (
        subject[0] != a + 1
        or encounter[1] != b
        or encounter[0] != subject[1] + 1
        or raw[subject[1] : encounter[0]] != b"/"
    ):
        raise ValueError("The two supplied identity ranges do not cover this wire heading")
    _key(_slice(raw, subject))
    _key(_slice(raw, encounter))


def _parse_cell(raw, shape):
    site, field, state, literal = (
        _span(raw, shape[k]) for k in ("span", "field_span", "state_span", "literal_span")
    )
    a, b = site
    if (field, state, literal) != ((a, a + 2), (a + 2, a + 3), (a + 3, b)):
        raise ValueError("Field, opcode and literal must be separate consecutive cell witnesses")
    if _slice(raw, field) not in FIELDS or _slice(raw, state) not in STATE_CODES:
        raise ValueError("The cell uses a code outside the documented wire grammar")
    _literal(_slice(raw, literal), 72)
    return Cell(site, field, state, literal)


def _parse_frame(raw, shape):
    site, heading, role, subject, encounter = (
        _span(raw, shape[k])
        for k in ("span", "heading_span", "role_span", "subject_span", "encounter_span")
    )
    a, b = site
    if (
        heading[0] != a
        or heading[1] >= b - 1
        or role != (a, a + 1)
        or _slice(raw, role) not in SOURCE
    ):
        raise ValueError("Frame heading or opcode range is invalid")
    if raw[heading[1] : heading[1] + 1] != b"[" or raw[b - 1 : b] != b"]":
        raise ValueError("Frame delimiters differ from the supplied geometry")
    _ids(raw, heading, subject, encounter)
    cells = tuple(sorted((_parse_cell(raw, c) for c in shape["cells"]), key=lambda c: c.span))
    cursor = heading[1] + 1
    for i, cell in enumerate(cells):
        if cell.span[0] != cursor or cell.span[1] > b - 1:
            raise ValueError("Supplied cells do not cover distinct original frame intervals")
        cursor = cell.span[1]
        if i < len(cells) - 1:
            if raw[cursor : cursor + 1] != b"|":
                raise ValueError("A cell separator is missing from its exact expected location")
            cursor += 1
    if cursor != b - 1:
        raise ValueError("The supplied geometry omitted one or more original cell bytes")
    return Frame(site, heading, role, subject, encounter, cells)


def _inputs(payload):
    if not isinstance(payload["input"], str):
        raise ValueError("The dense-wire payload input must be a UTF-8 JSON string")
    raw = payload["input"].encode("utf-8")
    target = Target(
        *(_span(raw, payload["target"][k]) for k in ("span", "subject_span", "encounter_span"))
    )
    lines = _line_spans(raw)
    if target.span != lines[0] or raw[target.span[0] : target.span[0] + 1] != b"@":
        raise ValueError("The supplied target is not the original target line")
    _ids(raw, target.span, target.subject, target.encounter)
    frames = tuple(sorted((_parse_frame(raw, f) for f in payload["frames"]), key=lambda f: f.span))
    if [f.span for f in frames] != lines[1:]:
        raise ValueError("The supplied geometry does not account for every original frame line")
    predictions = []
    for prop in payload["predictions"]:
        owner, field, value = (prop[k] for k in ("owner", "field", "value"))
        if not all(isinstance(x, str) for x in (owner, field, value)):
            raise ValueError("A model proposal must have string owner, field and value labels")
        predictions.append(Prediction(_span(raw, prop["cell_span"]), owner, field, value))
    return raw, target, frames, tuple(predictions)


def _schema():
    facts = []
    for code, (owner, field, values) in FIELDS.items():
        facts.append(f"relate field_schema({code.decode()},{owner},{field})")
        for name, value in zip(("plus", "minus", "question"), values, strict=True):
            facts.append(f"relate state_schema({field},{name},{value})")
    facts.extend(f"relate state_before({a},{b})" for a, b in combinations(sorted(STATE_NAMES), 2))
    facts.extend(f"relate owner_before({a},{b})" for a, b in combinations(OWNERS, 2))
    return facts


def _program(raw, target, frames, predictions, rules):
    # Native variables join opaque keys assigned by exact byte equality. Original
    # identities and literals stay in the caller data and outside the ADJ syntax.
    facts = _schema()
    refs = {}
    symbols = {}
    cells = {}
    cell_ids = {}
    frame_ids = {f"r{i}": f for i, f in enumerate(frames)}
    proposals = {}

    def key(span):
        spelling = _slice(raw, span)
        return symbols.setdefault(spelling, f"k{len(symbols)}")

    def cite(predicate, *arguments, span):
        origin = f"original_p{len(refs)}"
        refs[origin] = (predicate, arguments, span)
        a, b = span
        facts.append(
            f'relate {predicate}({",".join(arguments)}) source "{origin}" '
            f'locator "{a}:{b}" trust inferred'
        )

    cite("target_line", "note", span=target.span)
    cite("target_subject", key(target.subject), span=target.subject)
    cite("target_encounter", key(target.encounter), span=target.encounter)
    opcode = dict(zip(STATE_CODES, ("plus", "minus", "question"), strict=True))
    for ident, frame in frame_ids.items():
        cite("original_frame", ident, span=frame.span)
        cite("frame_heading", ident, span=frame.heading)
        cite(SOURCE[_slice(raw, frame.role)], ident, span=frame.role)
        cite("frame_subject", ident, key(frame.subject), span=frame.subject)
        cite("frame_encounter", ident, key(frame.encounter), span=frame.encounter)
        for cell in frame.cells:
            spot = f"c{len(cells)}"
            cells[spot] = (ident, cell)
            cell_ids[cell.span] = spot
            cite("frame_cell", ident, spot, span=cell.span)
            cite("whole_cell", spot, span=cell.span)
            cite("field_code", spot, _slice(raw, cell.field).decode("ascii"), span=cell.field)
            cite("state_opcode", spot, opcode[_slice(raw, cell.state)], span=cell.state)
            cite("literal_witness", spot, span=cell.literal)
    for i, prop in enumerate(
        sorted(set(predictions), key=lambda p: (p.span, p.owner, p.field, p.value))
    ):
        pid = f"p{i}"
        proposals[pid] = prop
        c = cell_ids.get(prop.span)
        if c is None:
            cite("unknown_prediction_site", pid, span=prop.span)
        else:
            owner = prop.owner if prop.owner in OWNERS else "unknown_owner"
            field = prop.field if prop.field in FIELD_NAMES else "unknown_field"
            value = prop.value if prop.value in STATE_NAMES else "unknown_value"
            cite("model_prediction", pid, c, owner, field, value, span=prop.span)
    return "\n".join(facts) + "\n" + rules, refs, frame_ids, cells, proposals


def _json_site(cell_id, owner, field, value, cell):
    return {
        "cell_id": cell_id,
        "owner": owner,
        "field": field,
        "value": value,
        "span": list(cell.span),
        "field_span": list(cell.field),
        "state_span": list(cell.state),
        "literal_span": list(cell.literal),
    }


def _find_citation(citations, name, span):
    if not any(tag == name and where == span for tag, _, where in citations):
        raise ValueError(f"Native assertion omitted its exact {name} witness")


def _assertion(result, citations, raw, target, frames, cells):
    b = result["bindings"]
    cell_id, owner, field, value = (b[x] for x in ("C", "O", "F", "V"))
    frame_id, cell = cells[cell_id]
    frame = frames[frame_id]
    for name, s in (
        ("target_line", target.span),
        ("target_subject", target.subject),
        ("target_encounter", target.encounter),
        ("original_frame", frame.span),
        ("frame_heading", frame.heading),
        ("report_opcode", frame.role),
        ("frame_subject", frame.subject),
        ("frame_encounter", frame.encounter),
        ("frame_cell", cell.span),
        ("whole_cell", cell.span),
        ("field_code", cell.field),
        ("state_opcode", cell.state),
        ("literal_witness", cell.literal),
        ("model_prediction", cell.span),
    ):
        _find_citation(citations, name, s)
    proposal_ids = sorted(
        a[0]
        for tag, a, s in citations
        if tag == "model_prediction" and s == cell.span and a[1:] == (cell_id, owner, field, value)
    )
    if not proposal_ids:
        raise ValueError("Native assertion lacks its own exact model prediction")
    result = _json_site(cell_id, owner, field, value, cell)
    result.update(
        {
            "frame_id": frame_id,
            "frame_span": list(frame.span),
            "heading_span": list(frame.heading),
            "source_opcode_span": list(frame.role),
            "subject_span": list(frame.subject),
            "encounter_span": list(frame.encounter),
            "target_subject_span": list(target.subject),
            "target_encounter_span": list(target.encounter),
            "literal": _slice(raw, cell.literal).decode("utf-8"),
            "prediction_ids": proposal_ids,
        }
    )
    return result


def _read(doc, refs, raw, target, frames, cells, proposals):
    # The receipt uses source IDs from this invocation. Resolve IDs and compare
    # locators before turning any native bindings into output records.
    answers = {}
    by_prefix = {}
    for query in doc["recall"]:
        name = query["query"].split("(", 1)[0]
        if name not in EXPECTED_QUERIES or name in answers:
            raise ValueError("Unexpected or duplicate native proof query")
        answers[name] = query["answers"]
        for j, answer in enumerate(query["answers"]):
            citations = set()
            for item in answer["citations"]:
                origin = item["source"]
                if not origin and item["locator"] is None:
                    continue
                if origin not in refs:
                    raise ValueError("Native proof cites an unknown source")
                datum = refs[origin]
                if item["locator"] != f"{datum[2][0]}:{datum[2][1]}":
                    raise ValueError("Native proof citation disagrees with its original byte range")
                citations.add(datum)
            by_prefix[name, j] = citations

    if answers.keys() != EXPECTED_QUERIES:
        raise ValueError("Native proof is missing a required query")

    def bindings(name):
        return [a["bindings"] for a in answers[name]]

    assertions = [
        _assertion(a, by_prefix["assertion", j], raw, target, frames, cells)
        for j, a in enumerate(answers["assertion"])
    ]
    assertions.sort(key=lambda x: x["span"])
    native_bindings = sorted(bindings("assertion"), key=lambda x: cells[x["C"]][1].span)
    by_cell = {a["cell_id"]: a for a in assertions}
    if len(by_cell) != len(assertions):
        raise ValueError("A single exact site produced incompatible assertions")
    eligible = [
        _json_site(x["C"], x["O"], x["F"], x["V"], cells[x["C"]][1]) for x in bindings("eligible")
    ]
    eligible.sort(key=lambda x: x["span"])
    if not by_cell.keys() <= set(x["cell_id"] for x in eligible):
        raise ValueError("A native assertion bypassed its structural eligibility proof")

    excluded = defaultdict(list)
    for row in bindings("excluded_source"):
        excluded[row["R"]].append(row["Reason"])
    current = {a["R"] for a in bindings("current_report")}
    source = []
    for frame_id, frame in frames.items():
        reasons = sorted(set(excluded[frame_id]))
        if bool(reasons) == (frame_id in current):
            raise ValueError("A native frame needs one authoritative status")
        source.append(
            {
                "frame_id": frame_id,
                "span": list(frame.span),
                "in_scope": frame_id in current,
                "exclusions": reasons,
            }
        )

    conflicts = []
    for row in bindings("conflicting_sites"):
        conflicts.append(
            {
                "field": row["F"],
                "left": {"cell_span": list(cells[row["A"]][1].span), "value": row["X"]},
                "right": {"cell_span": list(cells[row["B"]][1].span), "value": row["Y"]},
            }
        )
    conflicts.sort(key=lambda row: (row["left"]["cell_span"], row["right"]["cell_span"]))

    uncertainties = [
        by_cell[r["C"]]
        for r in sorted(bindings("explicit_uncertainty"), key=lambda x: cells[x["C"]][1].span)
    ]
    conjunctions = []
    for link in sorted(
        bindings("cross_owner_evidence"),
        key=lambda x: (cells[x["C"]][1].span, cells[x["D"]][1].span),
    ):
        a, b = by_cell[link["C"]], by_cell[link["D"]]
        if a["owner"] != link["O"] or b["owner"] != link["P"] or a["owner"] == b["owner"]:
            raise ValueError("A conjunction lacks accepted witnesses from two distinct owners")
        conjunctions.append(
            {
                "left": a["cell_id"],
                "left_owner": a["owner"],
                "right": b["cell_id"],
                "right_owner": b["owner"],
            }
        )

    rejected = defaultdict(list)
    for item in bindings("rejected_prediction"):
        rejected[item["P"]].append(item["Reason"])
    accepted = {item["P"] for item in bindings("accepted_prediction")}
    if accepted & rejected.keys() or accepted | rejected.keys() != proposals.keys():
        raise ValueError("A model proposal needs an unambiguous native acceptance decision")
    if accepted != {pid for assertion in assertions for pid in assertion["prediction_ids"]}:
        raise ValueError("Native acceptance decisions disagree with the cited assertions")
    dropped = []
    for pid, p in proposals.items():
        if pid in rejected:
            dropped.append(
                {
                    "prediction_id": pid,
                    "owner": p.owner,
                    "field": p.field,
                    "value": p.value,
                    "cell_span": list(p.span),
                    "reasons": sorted(set(rejected[pid])),
                }
            )
    return {
        "canonical_program": [
            {k: x[k] for k in ("owner", "field", "value", "span")} for x in assertions
        ],
        "assertions": assertions,
        "assertion_bindings": native_bindings,
        "structural_eligible": eligible,
        "structural_owner_pages": [o for o in OWNERS if any(x["owner"] == o for x in eligible)],
        "source_status": source,
        "conflicts": conflicts,
        "uncertainty": uncertainties,
        "conjunctions": conjunctions,
        "accepted_prediction_ids": sorted(accepted, key=lambda p: int(p[1:])),
        "rejected_predictions": dropped,
    }


def run(
    payload: dict,
    *,
    native_executable: str,
    execute: NativeExecutor,
    rules: str,
) -> dict:
    """Validate witnesses and return a native-backed, source-ordered program.

    The application binds the exact executable and file/process behavior in
    execute. Rules are caller-supplied text from the package resource. The
    return value includes the generated ADJ source and parsed receipt so an
    application can decide whether and where to persist them.
    """
    if not isinstance(native_executable, str) or not native_executable.strip():
        raise ValueError("The caller must name the native ADJ executable")
    if not isinstance(rules, str) or not rules.strip():
        raise ValueError("The caller must supply the dense-wire ADJ rules")

    # Close the inventory over the wire before delegating execution. A caller
    # cannot remove a contradictory cell by omitting its span or its model vote.
    raw, target, frames, predictions = _inputs(payload)
    source, refs, frame_ids, cells, proposals = _program(
        raw,
        target,
        frames,
        predictions,
        rules,
    )
    native_receipt = json.loads(execute(native_executable, source))
    proved = _read(native_receipt, refs, raw, target, frame_ids, cells, proposals)
    return proved | {"adj_program": source, "native_receipt": native_receipt}
