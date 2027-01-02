"""Native ADJ proof boundary for the controlled dense wire."""

import json
import unicodedata
from collections import defaultdict
from dataclasses import dataclass
from hashlib import sha256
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
QUERY_FIELDS = {
    "invocation_witness": ("I",),
    "assertion": ("C", "O", "F", "V"),
    "current_report": ("R",),
    "excluded_source": ("R", "Reason"),
    "eligible": ("C", "O", "F", "V"),
    "conflicting_sites": ("F", "A", "X", "B", "Y"),
    "explicit_uncertainty": ("C", "O", "F"),
    "cross_owner_evidence": ("C", "O", "D", "P"),
    "accepted_prediction": ("P",),
    "rejected_prediction": ("P", "Reason"),
}
MAX_WIRE_BYTES = 8192
MAX_FRAMES = 24
MAX_CELLS = 32
MAX_PROPOSALS = 128
MAX_LABEL_BYTES = 64
MAX_RULE_BYTES = 32768
MAX_NATIVE_OUTPUT_BYTES = 16 * 1024 * 1024
MAX_CITATIONS_PER_ROW = 256
Span = tuple[int, int]


class NativeExecutor(Protocol):
    """A consumer-bound capability limited to evaluating one ADJ program.

    The identifier is selected explicitly by the application. The proof package
    never resolves it through PATH and never opens a process or a file itself.
    """

    def __call__(self, native_executable: str, program: str, max_output_bytes: int, /) -> bytes:
        """Return bounded UTF-8 JSON bytes. Enforce the output budget during capture."""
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


def _bounded_bytes(value, limit, name):
    # Check the Python string first so encoding allocates at most four times
    # the byte budget, then count the actual wire encoding.
    if len(value) > limit:
        raise ValueError(f"{name} exceeds its UTF-8 byte budget")
    raw = value.encode("utf-8")
    if len(raw) > limit:
        raise ValueError(f"{name} exceeds its UTF-8 byte budget")
    return raw


def _bounded_items(value, limit, name):
    if not isinstance(value, (list, tuple)) or len(value) > limit:
        raise ValueError(f"{name} must be a sequence within its count budget of {limit}")
    return value


def _inputs(payload):
    if not isinstance(payload["input"], str):
        raise ValueError("The dense-wire payload input must be a UTF-8 JSON string")
    raw = _bounded_bytes(payload["input"], MAX_WIRE_BYTES, "Dense-wire input")
    frame_shapes = _bounded_items(payload["frames"], MAX_FRAMES, "Frames")
    proposal_shapes = _bounded_items(payload["predictions"], MAX_PROPOSALS, "Proposals")
    cell_budget = MAX_CELLS
    for frame in frame_shapes:
        cell_budget -= len(_bounded_items(frame["cells"], cell_budget, "Cells"))
    target = Target(
        *(_span(raw, payload["target"][k]) for k in ("span", "subject_span", "encounter_span"))
    )
    lines = _line_spans(raw)
    if target.span != lines[0] or raw[target.span[0] : target.span[0] + 1] != b"@":
        raise ValueError("The supplied target is not the original target line")
    _ids(raw, target.span, target.subject, target.encounter)
    frames = tuple(sorted((_parse_frame(raw, f) for f in frame_shapes), key=lambda f: f.span))
    if [f.span for f in frames] != lines[1:]:
        raise ValueError("The supplied geometry does not account for every original frame line")
    predictions = []
    for prop in proposal_shapes:
        owner, field, value = (prop[k] for k in ("owner", "field", "value"))
        if not all(isinstance(x, str) for x in (owner, field, value)):
            raise ValueError("A model proposal must have string owner, field and value labels")
        for label in (owner, field, value):
            _bounded_bytes(label, MAX_LABEL_BYTES, "Proposal label")
        predictions.append(Prediction(_span(raw, prop["cell_span"]), owner, field, value))
    return (
        raw,
        target,
        frames,
        sorted(set(predictions), key=lambda p: (p.span, p.owner, p.field, p.value)),
    )


def _schema():
    facts = []
    for code, (owner, field, values) in FIELDS.items():
        facts.append(f"relate field_schema({code.decode()},{owner},{field})")
        for name, value in zip(("plus", "minus", "question"), values, strict=True):
            facts.append(f"relate state_schema({field},{name},{value})")
    facts.extend(f"relate state_before({a},{b})" for a, b in combinations(sorted(STATE_NAMES), 2))
    facts.extend(f"relate owner_before({a},{b})" for a, b in combinations(OWNERS, 2))
    return facts


def _invocation_digest(raw, predictions, rules):
    # Lengths prevent ambiguity between components while preserving the original
    # note and rule bytes and a canonical encoding of the finite proposal set.
    proposal_bytes = json.dumps(
        [(p.span, p.owner, p.field, p.value) for p in predictions],
        ensure_ascii=True,
        separators=(",", ":"),
    ).encode("ascii")
    digest = sha256(b"dense-wire-proof:v1\x00")
    for component in (raw, proposal_bytes, rules):
        digest.update(len(component).to_bytes(8, "big"))
        digest.update(component)
    return digest.hexdigest()


def _program(raw, target, frames, predictions, rules, invocation):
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
        origin = f"original_{invocation}_p{len(refs)}"
        refs[origin] = (predicate, arguments, span)
        a, b = span
        facts.append(
            f'relate {predicate}({",".join(arguments)}) source "{origin}" '
            f'locator "{a}:{b}" trust inferred'
        )

    cite("invocation_witness", f"inv_{invocation}", span=target.span)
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
    for i, prop in enumerate(predictions):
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
    program = "\n".join(facts) + "\n? invocation_witness($I)\n" + rules
    return program, refs, frame_ids, cells, proposals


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


def _report_witnesses(target, frame):
    return (
        ("target_line", target.span),
        ("target_subject", target.subject),
        ("target_encounter", target.encounter),
        ("original_frame", frame.span),
        ("frame_heading", frame.heading),
        ("report_opcode", frame.role),
        ("frame_subject", frame.subject),
        ("frame_encounter", frame.encounter),
    )


def _cell_witnesses(cell):
    return (
        ("frame_cell", cell.span),
        ("whole_cell", cell.span),
        ("field_code", cell.field),
        ("state_opcode", cell.state),
        ("literal_witness", cell.literal),
    )


def _require_citations(citations, witnesses):
    cited = {(name, span) for name, _, span in citations}
    for name, span in witnesses:
        if (name, span) not in cited:
            raise ValueError(f"Native proof omitted its exact {name} witness")


def _assertion(b, citations, raw, target, frames, cells):
    cell_id, owner, field, value = (b[x] for x in QUERY_FIELDS["assertion"])
    frame_id, cell = cells[cell_id]
    frame = frames[frame_id]
    _require_citations(
        citations,
        _report_witnesses(target, frame)
        + _cell_witnesses(cell)
        + (("model_prediction", cell.span),),
    )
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


def _source_exclusions(raw, target, frame):
    role = _slice(raw, frame.role)
    if role == b"~":
        return ("reference",)
    if role == b"#":
        return ("question",)
    return tuple(
        reason
        for reason, expected, actual in (
            ("other_subject", target.subject, frame.subject),
            ("other_encounter", target.encounter, frame.encounter),
        )
        if _slice(raw, expected) != _slice(raw, actual)
    )


def _expected_bindings(raw, target, frames, cells, proposals, invocation):
    # Recheck the finite native contract from original bytes. Require complete
    # coverage of diagnostics so that missing conflicts cannot free a field.
    expected = {name: set() for name in QUERY_FIELDS}
    expected["invocation_witness"].add((f"inv_{invocation}",))
    exclusions = {rid: _source_exclusions(raw, target, frame) for rid, frame in frames.items()}
    for frame_id, reasons in exclusions.items():
        if reasons:
            expected["excluded_source"].update((frame_id, reason) for reason in reasons)
        else:
            expected["current_report"].add((frame_id,))

    by_field = defaultdict(list)
    typed = {}
    cell_ids = {}
    for cell_id, (frame_id, cell) in cells.items():
        owner, field, values = FIELDS[_slice(raw, cell.field)]
        value = values[STATE_CODES.index(_slice(raw, cell.state))]
        typed[cell_id] = (owner, field, value)
        cell_ids[cell.span] = cell_id
        if not exclusions[frame_id]:
            by_field[field].append((value, cell_id))

    conflicting_fields = set()
    for field, entries in by_field.items():
        for (value, left), (other, right) in combinations(sorted(entries), 2):
            if value != other:
                expected["conflicting_sites"].add((field, left, value, right, other))
                conflicting_fields.add(field)

    for field, entries in by_field.items():
        if field not in conflicting_fields:
            expected["eligible"].update((cell_id, *typed[cell_id]) for _, cell_id in entries)

    for pid, proposal in proposals.items():
        cell_id = cell_ids.get(proposal.span)
        if cell_id is None:
            expected["rejected_prediction"].add((pid, "not_a_cell_site"))
            continue
        frame_id, _ = cells[cell_id]
        labels = (proposal.owner, proposal.field, proposal.value)
        cell_binding = (cell_id, *labels)
        if cell_binding in expected["eligible"]:
            expected["assertion"].add(cell_binding)
            expected["accepted_prediction"].add((pid,))
            continue
        for reason in exclusions[frame_id]:
            expected["rejected_prediction"].add((pid, reason))
        if not exclusions[frame_id] and typed[cell_id][1] in conflicting_fields:
            expected["rejected_prediction"].add((pid, "field_conflict"))
        if labels != typed[cell_id]:
            expected["rejected_prediction"].add((pid, "wire_disagreement"))

    assertions = expected["assertion"]
    expected["explicit_uncertainty"] = {
        (cid, owner, field) for cid, owner, field, value in assertions if value == "uncertain"
    }
    expected["cross_owner_evidence"] = {
        (cid, owner, other_cid, other)
        for cid, owner, _, _ in assertions
        for other_cid, other, _, _ in assertions
        if OWNERS.index(owner) < OWNERS.index(other)
    }
    return expected


def _native_object(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("Native receipt contains a duplicate JSON key")
    return result


def _invalid_json_constant(value):
    raise ValueError(f"Native receipt contains invalid JSON constant {value}")


def _decode_receipt(reply):
    if not isinstance(reply, bytes):
        raise ValueError("Native executor must return UTF-8 bytes")
    if len(reply) > MAX_NATIVE_OUTPUT_BYTES:
        raise ValueError("Native output exceeds its byte budget")
    try:
        doc = json.loads(
            reply.decode("utf-8"),
            object_pairs_hook=_native_object,
            parse_constant=_invalid_json_constant,
        )
    except (UnicodeDecodeError, json.JSONDecodeError, RecursionError) as error:
        raise ValueError("Native executor returned malformed UTF-8 JSON") from error
    if not isinstance(doc, dict) or not isinstance(doc.get("recall"), list):
        raise ValueError("Native receipt is missing its recall array")
    return doc


def _read_citations(items, refs):
    if not isinstance(items, list) or len(items) > MAX_CITATIONS_PER_ROW:
        raise ValueError("Native proof citations exceed the row protocol")
    citations = set()
    for item in items:
        if not isinstance(item, dict) or not isinstance(item.get("source"), str):
            raise ValueError("Malformed native proof citation")
        origin = item["source"]
        locator = item.get("locator")
        if origin == "" and "locator" in item and locator is None:
            continue
        if origin not in refs:
            raise ValueError("Native proof cites an unknown source for this invocation")
        datum = refs[origin]
        if locator != f"{datum[2][0]}:{datum[2][1]}":
            raise ValueError("Native proof citation disagrees with its original byte range")
        citations.add(datum)
    if not citations:
        raise ValueError("Native proof has no citation from this invocation")
    return citations


def _read_bindings(doc, refs, expected):
    answers = {}
    for query in doc["recall"]:
        if not isinstance(query, dict) or not isinstance(query.get("query"), str):
            raise ValueError("Malformed native proof query")
        signature = query["query"]
        name = signature.split("(", 1)[0]
        if name not in QUERY_FIELDS or name in answers:
            raise ValueError("Unexpected or duplicate native proof query")
        fields = QUERY_FIELDS[name]
        if signature != f"{name}({', '.join(fields)})":
            raise ValueError(f"Native proof query has an unexpected signature for {name}")
        rows = query.get("answers")
        count = len(expected[name])
        max_count = count
        if name == "rejected_prediction":
            # ADJ can derive a single rejection from multiple conflicting
            # pairs. Each derivation must still cite its own proposal.
            conflict_rejections = sum(reason == "field_conflict" for _, reason in expected[name])
            max_count += conflict_rejections * len(expected["conflicting_sites"])
        if not isinstance(rows, list) or not count <= len(rows) <= max_count:
            raise ValueError(f"Native {name} has an unexpected number of bindings")
        if query.get("abstained") is not (not rows):
            raise ValueError(f"Native {name} has inconsistent abstention status")
        confirmed = set()
        validated = []
        for answer in rows:
            row = answer.get("bindings") if isinstance(answer, dict) else None
            if (
                not isinstance(row, dict)
                or row.keys() != set(fields)
                or not all(isinstance(v, str) for v in row.values())
            ):
                raise ValueError(f"Malformed native {name} binding")
            binding = tuple(row[key] for key in fields)
            if binding not in expected[name]:
                raise ValueError(f"Native {name} binding disagrees with the wire contract")
            if binding in confirmed and (
                name != "rejected_prediction" or binding[1] != "field_conflict"
            ):
                raise ValueError(f"Duplicate native {name} binding")
            confirmed.add(binding)
            validated.append((row, _read_citations(answer.get("citations"), refs)))
        if confirmed != expected[name]:
            raise ValueError(f"Native {name} omitted a required binding")
        answers[name] = validated
    if answers.keys() != QUERY_FIELDS.keys():
        raise ValueError("Native proof is missing a required query")
    return answers


def _read(doc, refs, raw, target, frames, cells, proposals, invocation):
    expected = _expected_bindings(raw, target, frames, cells, proposals, invocation)
    answers = _read_bindings(doc, refs, expected)
    _require_citations(answers["invocation_witness"][0][1], (("invocation_witness", target.span),))
    for row, cites in answers["current_report"]:
        _require_citations(cites, _report_witnesses(target, frames[row["R"]]))
    for row, cites in answers["excluded_source"]:
        frame = frames[row["R"]]
        reason = row["Reason"]
        witnesses = {
            "reference": (("reference_opcode", frame.role),),
            "question": (("question_opcode", frame.role),),
            "other_subject": (("report_opcode", frame.role), ("frame_subject", frame.subject)),
            "other_encounter": (
                ("report_opcode", frame.role),
                ("frame_encounter", frame.encounter),
            ),
        }
        _require_citations(cites, witnesses[reason])
    for row, cites in answers["eligible"]:
        frame_id, cell = cells[row["C"]]
        _require_citations(
            cites, _report_witnesses(target, frames[frame_id]) + _cell_witnesses(cell)
        )
    for row, cites in answers["conflicting_sites"]:
        for cell_id in (row["A"], row["B"]):
            frame_id, cell = cells[cell_id]
            _require_citations(
                cites, _report_witnesses(target, frames[frame_id]) + _cell_witnesses(cell)
            )

    for name in ("accepted_prediction", "rejected_prediction"):
        for row, cites in answers[name]:
            pid = row["P"]
            proposal = proposals[pid]
            tag = (
                "unknown_prediction_site"
                if row.get("Reason") == "not_a_cell_site"
                else "model_prediction"
            )
            if not any(
                t == tag and args[0] == pid and span == proposal.span for t, args, span in cites
            ):
                raise ValueError("Native decision omitted its exact proposal witness")

    def bindings(name):
        return [row for row, _ in answers[name]]

    assertions = [
        _assertion(row, cites, raw, target, frames, cells) for row, cites in answers["assertion"]
    ]
    assertions.sort(key=lambda x: x["span"])
    native_bindings = sorted(bindings("assertion"), key=lambda x: cells[x["C"]][1].span)
    by_cell = {a["cell_id"]: a for a in assertions}
    eligible = [
        _json_site(x["C"], x["O"], x["F"], x["V"], cells[x["C"]][1]) for x in bindings("eligible")
    ]
    eligible.sort(key=lambda x: x["span"])

    excluded = defaultdict(list)
    for row in bindings("excluded_source"):
        excluded[row["R"]].append(row["Reason"])
    current = {a["R"] for a in bindings("current_report")}
    source = []
    for frame_id, frame in frames.items():
        reasons = sorted(set(excluded[frame_id]))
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
    if not isinstance(rules, str):
        raise ValueError("The caller must supply the dense-wire ADJ rules")
    rule_bytes = _bounded_bytes(rules, MAX_RULE_BYTES, "Dense-wire rules")
    if not rule_bytes.strip():
        raise ValueError("The caller must supply the dense-wire ADJ rules")

    # Close the inventory over the wire before delegating execution. A caller
    # cannot remove a contradictory cell by omitting its span or its model vote.
    raw, target, frames, predictions = _inputs(payload)
    invocation = _invocation_digest(raw, predictions, rule_bytes)
    source, refs, frame_ids, cells, proposals = _program(
        raw,
        target,
        frames,
        predictions,
        rules,
        invocation,
    )
    native_receipt = _decode_receipt(execute(native_executable, source, MAX_NATIVE_OUTPUT_BYTES))
    proved = _read(native_receipt, refs, raw, target, frame_ids, cells, proposals, invocation)
    return proved | {"adj_program": source, "native_receipt": native_receipt}
