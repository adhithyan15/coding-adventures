"""Inert request journals do not authenticate any source loader or compiler."""

import copy
import dataclasses
import hashlib
import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_loader_journal as loader


def encode(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True) + "\n").encode()


def identity(raw):
    return {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def fixture(profile="fixed-fixture"):
    paths = loader.PROFILES[profile][1]
    sources = {path: raw for path, raw in zip(paths, (b"\xef\xbb\xbf// \xce\xbb\r\n", b"mod x;\r\n"), strict=True)}
    roles = loader.ROLE_PATHS[profile]
    requests = [{"index": 0, "operation": "cwd", "target": "none", "result": "fixed", "length": None, "sha256": None}]
    for role in ("root", "module"):
        requests.append({"index": len(requests), "operation": "text", "target": role, "result": "served",
                         **identity(sources[roles[role]])})
    return sources, loader.CONTEXT | {"profile": profile, "crate_name": loader.PROFILES[profile][0],
        "sources": [{"path": path, **identity(sources[path])} for path in paths], "requests": requests, "budget_exceeded": False}


def journal_for_sources(profile, sources):
    """Own inert metadata; this writer is not a compiler/source-loader witness."""
    _, value = fixture(profile)
    value["sources"] = [{"path": path, **identity(raw)} for path, raw in sources.items()]
    for row in value["requests"][1:]:
        row.update(identity(sources[loader.ROLE_PATHS[profile][row["target"]]]))
    return value


class CallerTrap:
    """Exact-type guards must not execute caller conversion or lookup hooks."""

    def __bytes__(self):
        raise AssertionError("caller bytes executed")

    def __iter__(self):
        raise AssertionError("caller iterator executed")

    def __getitem__(self, _):
        raise AssertionError("caller lookup executed")

    def __len__(self):
        raise AssertionError("caller length executed")


class LoaderJournalTests(unittest.TestCase):
    def setUp(self):
        self.sources, self.value = fixture()

    def check(self, value=None, *, sources=None, profile="fixed-fixture", require=True):
        function = loader.require_preloaded_reads if require else loader.decode_loader_journal
        return function(encode(self.value if value is None else value), profile=profile,
                        sources=self.sources if sources is None else sources)

    def refuses(self, value=None, **kwargs):
        with self.assertRaises(loader.LoaderJournalError) as error:
            self.check(value, **kwargs)
        self.assertNotIn("/input", str(error.exception))

    def test_raw_bom_crlf_utf8_contexts_frozen_records_and_metadata_only(self):
        for profile in loader.PROFILES:
            sources, value = fixture(profile)
            result = self.check(value, sources=sources, profile=profile)
            summary = result.describe()
            self.assertEqual(summary["served_text_count"], 2)
            self.assertEqual(summary["cwd_count"], 1)
            self.assertEqual(summary["producer_origin"], "not-authenticated")
            self.assertEqual(summary["source_loader_completeness"], "not-established")
            self.assertEqual(summary["capability_verdict"], "not-evaluated")
            self.assertNotIn("/input", str(summary))
            with self.assertRaises(dataclasses.FrozenInstanceError):
                result.budget_exceeded = True
            with self.assertRaises(dataclasses.FrozenInstanceError):
                result.requests[0].operation = "text"

    def test_existence_uses_map_membership_but_denied_text_and_all_binary_refuse(self):
        for target, result in (("root", "present"), ("module", "present"), ("other", "absent")):
            value = copy.deepcopy(self.value)
            value["requests"].append({"index": 3, "operation": "exists", "target": target, "result": result,
                                      "length": None, "sha256": None})
            self.check(value)
        for operation, target in (("text", "other"), ("binary", "root"), ("binary", "module"), ("binary", "other")):
            value = copy.deepcopy(self.value)
            value["requests"].append({"index": 3, "operation": operation, "target": target, "result": "denied",
                                      "length": None, "sha256": None})
            self.assertEqual(self.check(value, require=False).describe()["denied_read_count"], 1)
            self.refuses(value)

    def test_required_reads_cwd_and_budget_prefix_are_distinct_from_schema_data(self):
        for absent in ("root", "module", "none"):
            value = copy.deepcopy(self.value)
            value["requests"] = [row for row in value["requests"] if row["target"] != absent]
            for index, row in enumerate(value["requests"]):
                row["index"] = index
            self.check(value, require=False)
            self.refuses(value)
        value = self.value | {"requests": [], "budget_exceeded": False}
        self.check(value, require=False)
        self.refuses(value)
        self.refuses(self.value | {"budget_exceeded": True}, require=False)
        request = {"operation": "exists", "target": "other", "result": "absent", "length": None, "sha256": None}
        value = self.value | {"requests": [{"index": i, **request} for i in range(loader.MAX_REQUESTS)], "budget_exceeded": True}
        self.assertTrue(self.check(value, require=False).budget_exceeded)
        self.refuses(value)
        value["requests"].append({"index": loader.MAX_REQUESTS, **request})
        self.refuses(value, require=False)

    def test_exact_source_mapping_types_limits_and_original_identities(self):
        for sources in ({}, {**self.sources, "extra": b""}, {key: bytearray(raw) for key, raw in self.sources.items()},
                        {key: b"\xff" for key in self.sources}, {key: b"changed" for key in self.sources}):
            self.refuses(sources=sources)
        for sources in (None, [], True):
            with self.assertRaises(loader.LoaderJournalError):
                loader.decode_loader_journal(encode(self.value), profile="fixed-fixture", sources=sources)
        for profile in (None, [], "other"):
            self.refuses(profile=profile)
        value = copy.deepcopy(self.value)
        value["sources"][0]["sha256"] = hashlib.sha256(b"// \xce\xbb\n").hexdigest()
        self.refuses(value)
        for sources in (None, {}, [], [None], self.value["sources"][::-1]):
            self.refuses(self.value | {"sources": sources})

    def test_original_source_bytes_at_real_limit_and_over_limit_precede_json(self):
        for profile in loader.PROFILES:
            paths = loader.PROFILES[profile][1]
            sources = dict(zip(paths, (b"a" * (8 * 1024 * 1024), b"b" * (8 * 1024 * 1024)), strict=True))
            value = journal_for_sources(profile, sources)
            payload = encode(value)
            result = loader.require_preloaded_reads(payload, profile=profile, sources=sources)
            self.assertEqual(result.canonical, payload)
            self.assertEqual(result.describe()["served_text_count"], 2)
            self.assertEqual(result.describe()["producer_origin"], "not-authenticated")
            self.assertEqual(result.describe()["eligibility"], "not-evaluated")
            self.assertTrue(all(row["length"] == 8 * 1024 * 1024 for row in value["sources"]))
            for path in paths:
                oversized = sources | {path: sources[path] + b"x"}
                for journal_bytes in (payload, b"not JSON"):
                    with self.assertRaisesRegex(loader.LoaderJournalError, "^loader journal expected source exceeds bounds$"):
                        loader.decode_loader_journal(journal_bytes, profile=profile, sources=oversized)

    def test_full_request_count_preserves_required_reads_and_budget_unknowns(self):
        for profile in loader.PROFILES:
            sources, value = fixture(profile)
            for index in range(3, 1024):
                value["requests"].append({"index": index, "operation": "exists", "target": "other",
                                          "result": "absent", "length": None, "sha256": None})
            complete = loader.require_preloaded_reads(encode(value), profile=profile, sources=sources)
            self.assertEqual(len(complete.requests), 1024)
            self.assertFalse(complete.budget_exceeded)
            value["budget_exceeded"] = True
            self.assertTrue(loader.decode_loader_journal(encode(value), profile=profile, sources=sources).budget_exceeded)
            with self.assertRaisesRegex(loader.LoaderJournalError, "^loader journal preloaded read predicate is unsatisfied$"):
                loader.require_preloaded_reads(encode(value), profile=profile, sources=sources)
            value["requests"].append(value["requests"][-1] | {"index": 1024})
            with self.assertRaisesRegex(loader.LoaderJournalError, "^loader journal request count exceeds bounds$"):
                loader.decode_loader_journal(encode(value), profile=profile, sources=sources)

    def test_actual_json_bounds_are_separate_from_complete_journals(self):
        for profile in loader.PROFILES:
            sources, value = fixture(profile)
            for at_limit, beyond in ((b"[" * 8 + b"0" + b"]" * 8, b"[" * 9 + b"0" + b"]" * 9),
                                     (b"[" + b"0," * 99999 + b"0]", b"[" + b"0," * 100000 + b"0]")):
                with self.assertRaisesRegex(loader.LoaderJournalError, "^loader journal fields are unsupported$"):
                    loader.decode_loader_journal(at_limit, profile=profile, sources=sources)
                with self.assertRaisesRegex(loader.LoaderJournalError, "^loader journal JSON is unsupported$"):
                    loader.decode_loader_journal(beyond, profile=profile, sources=sources)
            payload = encode(value)
            padded = payload + b" " * (256 * 1024 - len(payload))
            self.assertEqual(len(padded), 256 * 1024)
            with self.assertRaisesRegex(loader.LoaderJournalError, "^loader journal bytes are not canonical$"):
                loader.decode_loader_journal(padded, profile=profile, sources=sources)
            with self.assertRaisesRegex(loader.LoaderJournalError, "^loader journal JSON is unsupported$"):
                loader.decode_loader_journal(padded + b" ", profile=profile, sources=sources)

    def test_closed_data_arguments_do_not_execute_caller_hooks(self):
        trap = CallerTrap()
        payload = encode(self.value)
        for function in (loader.decode_loader_journal, loader.require_preloaded_reads):
            for kwargs in ({"profile": trap, "sources": self.sources}, {"profile": "fixed-fixture", "sources": trap},
                           {"profile": "fixed-fixture", "sources": self.sources | {next(iter(self.sources)): trap}}):
                with self.assertRaises(loader.LoaderJournalError):
                    function(payload, **kwargs)
            with self.assertRaises(loader.LoaderJournalError):
                function(trap, profile="fixed-fixture", sources=self.sources)
            for hook in ("provider", "reader", "parser", "max_bytes", "max_source", "max_requests"):
                with self.assertRaises(TypeError):
                    function(payload, profile="fixed-fixture", sources=self.sources, **{hook: trap})

    def test_exact_context_and_request_shapes_cannot_expand_authority(self):
        for key in self.value.keys() - {"sources", "requests", "budget_exceeded"}:
            self.refuses(self.value | {key: "unsupported"})
        for key in self.value:
            value = copy.deepcopy(self.value)
            del value[key]
            self.refuses(value)
        self.refuses(self.value | {"approved": True})
        for requests in (None, {}, [None]):
            self.refuses(self.value | {"requests": requests})
        for replacement in (None, 1, "false"):
            self.refuses(self.value | {"budget_exceeded": replacement})
        for field, replacements in {"index": [True, -1, 1], "operation": [None, [], "open"],
                                    "target": [None, [], "other", "root"], "result": [None, "served", "denied"],
                                    "length": [1], "sha256": ["0" * 64]}.items():
            for replacement in replacements:
                value = copy.deepcopy(self.value)
                value["requests"][0][field] = replacement
                self.refuses(value)
        for change in ({"length": True}, {"length": -1}, {"sha256": None}, {"sha256": "A" * 64},
                       {"sha256": "0" * 64}, {"result": "absent"}, {"extra": True}):
            value = copy.deepcopy(self.value)
            value["requests"][1].update(change)
            self.refuses(value)

    def test_malformed_noncanonical_json_and_global_resource_limits(self):
        payload = encode(self.value)
        for invalid in (None, "text", bytearray(payload), b"", b"\xff", payload[:-1], payload + b"\n",
                        payload.replace(b'"index":0', b'"index":0.0', 1), b'{"n":NaN}', b'{"a":1,"a":2}',
                        b"[" * 9 + b"0" + b"]" * 9, payload.replace(b'"cwd"', b'"\\u0063wd"', 1),
                        b"x" * (256 * 1024 + 1)):
            with self.assertRaises(loader.LoaderJournalError):
                loader.decode_loader_journal(invalid, profile="fixed-fixture", sources=self.sources)


if __name__ == "__main__":
    unittest.main()
