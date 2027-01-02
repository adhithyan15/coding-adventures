"""Exercise the pure input, executor, and citation boundaries."""

import json
import re
import unittest
from copy import deepcopy
from importlib.resources import files

from fixture_wire import Wire

from dense_wire_proof import run

RULES = files("dense_wire_proof").joinpath("dense-rules.adj").read_text(encoding="utf-8")
CLI = "/explicit/native-adj"
QUERIES = tuple(line[2:] for line in RULES.splitlines() if line.startswith("? "))
CITATION = re.compile(r'^relate (\w+)\([^\n]+\) source "(\w+)" locator "([0-9:]+)"')


def empty_receipt():
    return {"recall": [{"query": query, "answers": []} for query in QUERIES]}


def set_result(receipt, name, bindings, citations=()):
    query = next(row for row in receipt["recall"] if row["query"].startswith(name + "("))
    query["answers"].append({"bindings": bindings, "citations": list(citations)})


class ContractTests(unittest.TestCase):
    def setUp(self):
        wire = Wire()
        (cell,) = wire.frame("!", [("sw", "+", "Écho")])
        wire.predict(cell, "symptom", "sweating", "present")
        self.payload = wire.payload()

    def test_explicit_executor_receives_program_without_literal_or_identity_text(self):
        calls = []
        reply = empty_receipt()

        def execute(executable, program):
            calls.append((executable, program))
            return json.dumps(reply)

        result = run(Wire().payload(), native_executable=CLI, execute=execute, rules=RULES)
        self.assertEqual(calls, [(CLI, result["adj_program"])])
        self.assertIn('target_line(note) source "original_p0" locator "0:11"', calls[0][1])
        self.assertNotIn("Éla", calls[0][1])
        self.assertEqual(result["canonical_program"], [])
        self.assertEqual(result["native_receipt"], reply)

    def test_malformed_wire_never_invokes_executor(self):
        def must_not_execute(*args):
            self.fail("invalid input reached the executor")

        frame = self.payload["frames"][0]
        invalid = [
            ("JSON string", lambda p: p.update(input=[])),
            ("integer byte offsets", lambda p: p["target"].update(span=[False, 5])),
            ("escaped", lambda p: p["target"].update(span=[0, 10000])),
            ("original target", lambda p: p.update(input=p["input"].replace("@", "!", 1))),
            ("Blank lines", lambda p: p.update(input=p["input"] + "\n\n")),
            ("identity ranges", lambda p: p.update(input=p["input"].replace("/", ":", 1))),
            ("disallowed character", lambda p: p.update(input=p["input"].replace("la", ".a", 1))),
            ("opcode range", lambda p: p["frames"][0].update(role_span=frame["heading_span"])),
            ("Frame delimiters", lambda p: p.update(input=p["input"].replace("[", "(", 1))),
            ("wire grammar", lambda p: p.update(input=p["input"].replace("sw+", "xx+", 1))),
            ("string owner", lambda p: p["predictions"][0].update(owner=False)),
            ("separator", lambda p: p["frames"][0]["cells"].extend(frame["cells"])),
        ]
        for pattern, change in invalid:
            with self.subTest(error=pattern):
                payload = deepcopy(self.payload)
                change(payload)
                with self.assertRaisesRegex(ValueError, pattern):
                    run(payload, native_executable=CLI, execute=must_not_execute, rules=RULES)

    def test_rejects_missing_executor_selection_or_rule_text(self):
        def must_not_execute(*args):
            self.fail("missing dependency reached the executor")

        for executable, rules, error in (("", RULES, "executable"), (CLI, "", "rules")):
            with self.subTest(error=error), self.assertRaisesRegex(ValueError, error):
                run(
                    self.payload,
                    native_executable=executable,
                    execute=must_not_execute,
                    rules=rules,
                )

    def test_missing_target_after_display(self):
        payload = Wire().payload()
        payload["input"] = ";visual text"
        with self.assertRaisesRegex(ValueError, "target is absent"):
            run(payload, native_executable=CLI, execute=self.fail, rules=RULES)

    def test_invalid_separator_between_two_complete_cells(self):
        wire = Wire()
        wire.frame("!", [("sw", "+", "one"), ("sw", "-", "two")])
        payload = wire.payload()
        payload["input"] = payload["input"].replace("|", ":", 1)
        with self.assertRaisesRegex(ValueError, "separator"):
            run(payload, native_executable=CLI, execute=self.fail, rules=RULES)

    def test_cells_cannot_leave_a_gap_in_supplied_frame_inventory(self):
        wire = Wire()
        wire.frame("!", [("sw", "+", "one"), ("sw", "-", "two")])
        payload = wire.payload()
        payload["frames"][0]["cells"].pop(0)
        with self.assertRaisesRegex(ValueError, "distinct original frame intervals"):
            run(payload, native_executable=CLI, execute=self.fail, rules=RULES)

    def test_incomplete_unknown_and_duplicate_recall_queries_fail(self):
        def invoke(reply):
            run(
                self.payload,
                native_executable=CLI,
                execute=lambda *_: json.dumps(reply),
                rules=RULES,
            )

        reply = empty_receipt()
        reply["recall"].pop()
        with self.assertRaisesRegex(ValueError, "missing a required query"):
            invoke(reply)
        for name in ("unrequested", "assertion"):
            reply = empty_receipt()
            reply["recall"].append({"query": name + "()", "answers": []})
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "native proof query"):
                invoke(reply)

    def test_proof_citation_and_model_bindings_are_checked(self):
        for defect, error in (
            ("locator", "original byte range"),
            ("origin", "unknown source"),
            ("missing_witness", "exact target_line witness"),
            ("different_model", "own exact model prediction"),
            ("duplicate", "incompatible assertions"),
            ("eligibility", "structural eligibility"),
            ("source", "one authoritative status"),
            ("owners", "two distinct owners"),
            ("rejected_accepted", "unambiguous native acceptance"),
            ("accepted_without_assertion", "disagree with the cited assertions"),
        ):
            with self.subTest(defect=defect), self.assertRaisesRegex(ValueError, error):
                run(
                    self.payload,
                    native_executable=CLI,
                    execute=lambda executable, source: malformed_reply(source, defect),
                    rules=RULES,
                )


def malformed_reply(source, defect):
    citations = []
    for line in source.splitlines():
        if match := CITATION.match(line):
            tag, origin, locator = match.groups()
            if defect == "missing_witness" and tag == "target_line":
                continue
            if tag == "target_line":
                if defect == "locator":
                    locator = "0:1"
                if defect == "origin":
                    origin = "unrecognized"
            citations.append({"source": origin, "locator": locator})

    reply = empty_receipt()
    state = {"C": "c0", "O": "symptom", "F": "sweating", "V": "present"}
    set_result(reply, "current_report", {"R": "r0"})
    if defect != "eligibility":
        set_result(reply, "eligible", state)
    if defect == "source":
        set_result(reply, "excluded_source", {"R": "r0", "Reason": "question"})
    if defect == "different_model":
        state = state | {"V": "absent"}
    if defect != "accepted_without_assertion":
        set_result(reply, "assertion", state, citations)
    if defect == "duplicate":
        set_result(reply, "assertion", state, citations)
    if defect == "owners":
        set_result(
            reply, "cross_owner_evidence", {"C": "c0", "D": "c0", "O": "symptom", "P": "neuro"}
        )
    if defect == "rejected_accepted":
        set_result(reply, "rejected_prediction", {"P": "p0", "Reason": "question"})
    set_result(reply, "accepted_prediction", {"P": "p0"})
    return json.dumps(reply)
