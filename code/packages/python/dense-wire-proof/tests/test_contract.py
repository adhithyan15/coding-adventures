"""Exercise the pure input, executor, and citation boundaries."""

import json
import re
import unittest
from copy import deepcopy
from importlib.resources import files

from fixture_wire import Wire

from dense_wire_proof import run
from dense_wire_proof.core import (
    MAX_CELLS,
    MAX_FRAMES,
    MAX_LABEL_BYTES,
    MAX_NATIVE_OUTPUT_BYTES,
    MAX_PROPOSALS,
    MAX_RULE_BYTES,
    MAX_WIRE_BYTES,
)

RULES = files("dense_wire_proof").joinpath("dense-rules.adj").read_text(encoding="utf-8")
CLI = "/explicit/native-adj"
CITATION = re.compile(r'^relate (\w+)\(([^\n]+)\) source "(\w+)" locator "([0-9:]+)"')


def query_signatures(program):
    return [
        line[2:].replace("$", "").replace(",", ", ")
        for line in program.splitlines()
        if line.startswith("? ")
    ]


def query_row(receipt, name):
    return next(row for row in receipt["recall"] if row["query"].startswith(name + "("))


def add_result(receipt, name, bindings, citations):
    row = query_row(receipt, name)
    row["answers"].append({"bindings": bindings, "citations": citations.copy()})
    row["abstained"] = False


def fixture_receipt(program, report=False):
    queries = query_signatures(program)
    receipt = {"recall": [{"query": query, "answers": [], "abstained": True} for query in queries]}
    citations = []
    for line in program.splitlines():
        if match := CITATION.match(line):
            tag, operand, origin, locator = match.groups()
            citation = {"source": origin, "locator": locator}
            citations.append(citation)
            if tag == "invocation_witness":
                add_result(receipt, tag, {"I": operand}, [citation])
    if report:
        site = {"C": "c0", "O": "symptom", "F": "sweating", "V": "present"}
        add_result(receipt, "current_report", {"R": "r0"}, citations)
        add_result(receipt, "eligible", site.copy(), citations)
        add_result(receipt, "assertion", site.copy(), citations)
        add_result(receipt, "accepted_prediction", {"P": "p0"}, citations)
    return receipt


def encoded(value):
    return json.dumps(value).encode("utf-8")


class ContractTests(unittest.TestCase):
    def setUp(self):
        wire = Wire()
        (cell,) = wire.frame("!", [("sw", "+", "Écho")])
        wire.predict(cell, "symptom", "sweating", "present")
        self.payload = wire.payload()

    def test_explicit_executor_receives_program_without_literal_or_identity_text(self):
        calls = []

        def execute(executable, program, budget):
            calls.append((executable, program, budget))
            return encoded(fixture_receipt(program))

        result = run(Wire().payload(), native_executable=CLI, execute=execute, rules=RULES)
        self.assertEqual(calls, [(CLI, result["adj_program"], MAX_NATIVE_OUTPUT_BYTES)])
        self.assertRegex(
            result["adj_program"],
            r'target_line\(note\) source "original_[a-f0-9]{64}_p1" locator "0:11"',
        )
        self.assertNotIn("Éla", result["adj_program"])
        self.assertEqual(result["canonical_program"], [])
        self.assertEqual(result["native_receipt"], fixture_receipt(result["adj_program"]))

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

    def test_byte_and_cardinality_limits_apply_before_execution(self):
        def must_not_execute(*args):
            self.fail("oversized input reached the executor")

        frame = self.payload["frames"][0]
        cases = [
            ("Dense-wire input", lambda p: p.update(input="a" * (MAX_WIRE_BYTES + 1))),
            ("Dense-wire input", lambda p: p.update(input="é" * (MAX_WIRE_BYTES // 2 + 1))),
            ("Frames", lambda p: p.update(frames=[frame] * (MAX_FRAMES + 1))),
            ("Frames", lambda p: p.update(frames=iter([frame]))),
            ("Cells", lambda p: p["frames"][0].update(cells=frame["cells"] * (MAX_CELLS + 1))),
            ("Proposals", lambda p: p.update(predictions=p["predictions"] * (MAX_PROPOSALS + 1))),
            (
                "Proposal label",
                lambda p: p["predictions"][0].update(owner="a" * (MAX_LABEL_BYTES + 1)),
            ),
        ]
        for error, change in cases:
            with self.subTest(error=error), self.assertRaisesRegex(ValueError, error):
                payload = deepcopy(self.payload)
                change(payload)
                run(payload, native_executable=CLI, execute=must_not_execute, rules=RULES)
        with self.assertRaisesRegex(ValueError, "Dense-wire rules"):
            run(
                self.payload,
                native_executable=CLI,
                execute=must_not_execute,
                rules="?" * (MAX_RULE_BYTES + 1),
            )

    def test_receipts_require_bounded_utf8_bytes_and_valid_json(self):
        for reply, error in (
            ("{}", "UTF-8 bytes"),
            (b" " * (MAX_NATIVE_OUTPUT_BYTES + 1), "output exceeds"),
            (b"\xff", "malformed UTF-8 JSON"),
            (b"[", "malformed UTF-8 JSON"),
            (b'{"recall": [], "recall": []}', "duplicate JSON key"),
            (b'{"recall": NaN}', "invalid JSON constant"),
            (b"[]", "recall array"),
            (b'{"recall": 0}', "recall array"),
        ):
            with self.subTest(error=error), self.assertRaisesRegex(ValueError, error):
                run(self.payload, native_executable=CLI, execute=lambda *_: reply, rules=RULES)

    def test_invocation_tracks_original_bytes_proposals_and_rule_text(self):
        def normal(executable, program, budget):
            return encoded(fixture_receipt(program, report=True))

        initial = run(self.payload, native_executable=CLI, execute=normal, rules=RULES)
        duplicate = deepcopy(self.payload)
        duplicate["predictions"].extend(duplicate["predictions"])
        replay = run(duplicate, native_executable=CLI, execute=normal, rules=RULES)
        self.assertEqual(initial, replay)

        def replay_old(executable, program, budget):
            return encoded(initial["native_receipt"])

        relabeled = deepcopy(self.payload)
        relabeled["predictions"][0]["value"] = "absent"
        revised = self.payload | {"input": self.payload["input"].replace("Écho", "Élan")}
        for payload, rules in (
            (revised, RULES),
            (relabeled, RULES),
            (self.payload, RULES + "\n"),
        ):
            with (
                self.subTest(rules_length=len(rules)),
                self.assertRaisesRegex(ValueError, "invocation_witness binding"),
            ):
                run(payload, native_executable=CLI, execute=replay_old, rules=rules)

    def test_incomplete_unknown_and_malformed_recall_queries_fail(self):
        alterations = (
            (lambda doc: doc["recall"].pop(), "missing a required query"),
            (lambda doc: doc["recall"].append({"query": "unknown()"}), "native proof query"),
            (lambda doc: doc["recall"].append(doc["recall"][0]), "native proof query"),
            (lambda doc: doc["recall"].append(None), "Malformed native proof query"),
            (lambda doc: doc["recall"][0].update(query="invocation_witness(X)"), "signature"),
            (lambda doc: doc["recall"][0].update(abstained=True), "abstention status"),
            (lambda doc: doc["recall"][0].update(answers=None), "number of bindings"),
        )
        for alter, error in alterations:

            def execute(executable, program, budget):
                reply = fixture_receipt(program, report=True)
                alter(reply)
                return encoded(reply)

            with self.subTest(error=error), self.assertRaisesRegex(ValueError, error):
                run(self.payload, native_executable=CLI, execute=execute, rules=RULES)

    def test_incomplete_and_inconsistent_native_proofs_fail(self):
        for defect, error in (
            ("locator", "original byte range"),
            ("origin", "unknown source"),
            ("missing_witness", "exact target_line witness"),
            ("missing_proposal", "exact proposal witness"),
            ("invalid_citation", "Malformed native proof citation"),
            ("citation_shape", "citations exceed"),
            ("empty_citations", "no citation"),
            ("different_model", "assertion binding"),
            ("malformed_binding", "Malformed native assertion binding"),
            ("duplicate", "number of bindings"),
            ("eligibility", "number of bindings"),
            ("eligibility_value", "eligible binding"),
            ("source", "current_report binding"),
            ("owners", "number of bindings"),
            ("rejection", "number of bindings"),
            ("accepted", "accepted_prediction binding"),
            ("missing_assertion", "number of bindings"),
        ):
            with self.subTest(defect=defect), self.assertRaisesRegex(ValueError, error):
                run(
                    self.payload,
                    native_executable=CLI,
                    execute=lambda executable, source, budget: malformed_reply(source, defect),
                    rules=RULES,
                )


def malformed_reply(source, defect):
    reply = fixture_receipt(source, report=True)
    assertion = query_row(reply, "assertion")
    row = assertion["answers"][0]
    if defect == "locator":
        row["citations"][0] = row["citations"][0] | {"locator": "0:1"}
    if defect == "origin":
        row["citations"][0] = {"source": "another_run", "locator": "0:11"}
    if defect == "missing_witness":
        row["citations"].pop(1)
    if defect == "missing_proposal":
        query_row(reply, "accepted_prediction")["answers"][0]["citations"].pop()
    if defect == "invalid_citation":
        row["citations"][0] = {}
    if defect == "citation_shape":
        row["citations"] = None
    if defect == "empty_citations":
        row["citations"] = [{"source": "", "locator": None}]
    if defect == "different_model":
        row["bindings"]["V"] = "absent"
    if defect == "malformed_binding":
        row["bindings"]["O"] = 12
    if defect == "duplicate":
        assertion["answers"].append(row)
    if defect == "eligibility":
        query_row(reply, "eligible")["answers"].clear()
    if defect == "eligibility_value":
        query_row(reply, "eligible")["answers"][0]["bindings"]["F"] = "ecg"
    if defect == "source":
        query_row(reply, "current_report")["answers"][0]["bindings"]["R"] = "r1"
    if defect == "owners":
        add_result(reply, "cross_owner_evidence", {"C": "c0"}, row["citations"])
    if defect == "rejection":
        add_result(
            reply, "rejected_prediction", {"P": "p0", "Reason": "question"}, row["citations"]
        )
    if defect == "accepted":
        query_row(reply, "accepted_prediction")["answers"][0]["bindings"]["P"] = "p1"
    if defect == "missing_assertion":
        assertion["answers"].clear()
    return encoded(reply)
