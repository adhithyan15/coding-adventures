"""Infrastructure fixtures only. These strings never become training prose."""
from __future__ import annotations

import copy
import gzip
import json
import tempfile
import unittest
from pathlib import Path

from . import cli
from . import contract as c
from . import selection as s
from . import worksheet as w

SOURCE = "α 7 mM; α 7 mM\n".encode()


def frame(**changes):
    return {"kind": "fact", "subject": "fixture_subject", "predicate": "fixture_measurement", "value": "fixture_value",
            "polarity": "affirmed", "certainty": "certain", "time": "unknown", "quantity": "7", "unit": "mM",
            "evidence": [{"quote": "α 7 mM", "occurrence": 0}], **changes}


def completed(identity, frames=None, *, coverage="complete"):
    obj = c.blank("packet", ["unit"], identity)
    obj["reviewer_id"] = identity
    obj["attestation"] = dict.fromkeys(sorted(c.ATTESTATIONS), True)
    obj["units"][0].update(coverage=coverage, frames=[frame()] if frames is None else frames)
    return obj


def adjudication(first, second, *, reviewer="third", unit=None):
    return {"format": 1, "packet_sha256": "packet", "review_sha256": [c.digest(first), c.digest(second)],
            "reviewer_id": reviewer, "attestation": dict.fromkeys(sorted(c.ATTESTATIONS), True),
            "resolutions": [{"unit": unit or completed("third")["units"][0], "rationale": "Reviewed fixture disagreement."}]}


class ReviewTests(unittest.TestCase):
    def test_repeated_utf8_quotes_use_byte_offsets_and_overlapping_occurrences(self):
        span = c.anchor(SOURCE, "α 7 mM", 1)
        self.assertEqual(SOURCE[span["start"]:span["end"]], "α 7 mM".encode())
        self.assertEqual(span["start"], 9)
        self.assertEqual(c.anchor(b"aaa", "aa", 1)["start"], 1)
        for quote, occurrence in (("missing", 0), ("α", 2), ("α", True), ("", 0)):
            with self.assertRaises(c.Invalid):
                c.anchor(SOURCE, quote, occurrence)

    def test_discontinuous_and_overlapping_frames_are_not_constrained_to_reader_v1(self):
        rich = frame(evidence=[{"quote": "α", "occurrence": 1}, {"quote": "7 mM", "occurrence": 0}])
        result = c.frames(SOURCE, [frame(), rich])
        self.assertEqual(len(result), 2)
        self.assertEqual(len(next(x for x in result if len(x["evidence"]) == 2)["evidence"]), 2)

    def test_quantity_unit_and_assertion_states_fail_closed(self):
        for change in ({"quantity": "8"}, {"unit": "mm"}, {"quantity": None}, {"kind": "query"},
                       {"kind": "uncertainty"}, {"polarity": "unknown"}, {"evidence": []}, {"extra": 1}):
            with self.assertRaises(c.Invalid):
                c.frames(SOURCE, [frame(**change)])
        query = frame(kind="query", polarity="unknown", certainty="unknown")
        self.assertEqual(c.frames(SOURCE, [query])[0]["kind"], "query")

    def test_duplicate_spans_and_frames_are_rejected(self):
        with self.assertRaises(c.Invalid):
            c.frames(SOURCE, [frame(), frame()])
        with self.assertRaises(c.Invalid):
            c.frames(SOURCE, [frame(evidence=[{"quote": "α", "occurrence": 0}] * 2)])

    def test_blank_templates_and_partial_reviews_never_export_negatives(self):
        blank = c.canonical(c.blank("packet", ["unit"], "assignment"))
        report, output = c.compare("packet", {"unit": SOURCE}, blank, blank)
        self.assertEqual(output, [])
        self.assertEqual(report["units"][0]["status"], "pending")
        a, b = completed("one"), completed("two", coverage="partial")
        report, output = c.compare("packet", {"unit": SOURCE}, c.canonical(a), c.canonical(b))
        self.assertEqual(report["exportable_units"], 0)

    def test_empty_complete_annotation_requires_explicit_rationale(self):
        unit = completed("one", frames=[])["units"][0]
        with self.assertRaises(c.Invalid):
            c.checked_unit(unit, SOURCE)
        unit["empty_reason"] = "No extractable fixture assertions."
        self.assertEqual(c.checked_unit(unit, SOURCE)["frames"], [])
        unit["coverage"] = "not_started"
        unit["frames"] = [frame()]
        with self.assertRaises(c.Invalid):
            c.checked_unit(unit, SOURCE)

    def test_consensus_ignores_order_and_notes_but_not_semantics(self):
        other = frame(value="another_fixture", evidence=[{"quote": "α 7 mM", "occurrence": 1}])
        a = completed("one", [frame(), other])
        b = completed("two", [other, frame()])
        b["units"][0]["notes"] = "Independent note."
        report, output = c.compare("packet", {"unit": SOURCE}, c.canonical(a), c.canonical(b))
        self.assertEqual(report["exportable_units"], 1)
        self.assertEqual(output[0]["label_status"], "human_attested_consensus")

    def test_missing_human_attestation_cannot_become_eligible(self):
        a, b = completed("one"), completed("two")
        a["attestation"]["clinical_qualification_confirmed_by_owner"] = False
        _, output = c.compare("packet", {"unit": SOURCE}, c.canonical(a), c.canonical(b))
        self.assertEqual(output, [])

    def test_reviewer_identity_and_packet_bindings_are_checked(self):
        a = c.canonical(completed("one"))
        with self.assertRaises(c.Invalid):
            c.compare("packet", {"unit": SOURCE}, a, a)
        with self.assertRaises(c.Invalid):
            c.review(a, "different-packet", {"unit": SOURCE})
        bad = completed("../outside")
        with self.assertRaises(c.Invalid):
            c.review(c.canonical(bad), "packet", {"unit": SOURCE})

    def test_every_unit_must_be_retained_even_when_unreviewed(self):
        bad = completed("one")
        bad["units"] = []
        with self.assertRaises(c.Invalid):
            c.review(c.canonical(bad), "packet", {"unit": SOURCE})

    def test_disagreement_requires_a_distinct_attested_adjudicator(self):
        a, b = c.canonical(completed("one")), c.canonical(completed("two", [frame(value="other_fixture")]))
        report, output = c.compare("packet", {"unit": SOURCE}, a, b)
        self.assertEqual(report["units"][0]["status"], "disagreement")
        self.assertEqual(output, [])
        with self.assertRaises(c.Invalid):
            c.compare("packet", {"unit": SOURCE}, a, b, c.canonical(adjudication(a, b, reviewer="one")))
        report, output = c.compare("packet", {"unit": SOURCE}, a, b, c.canonical(adjudication(a, b)))
        self.assertEqual(output[0]["adjudicator"], "third")
        self.assertEqual(report["units"][0]["status"], "adjudicated")

    def test_stale_or_unnecessary_adjudication_does_not_override_reviews(self):
        a, b = c.canonical(completed("one")), c.canonical(completed("two"))
        with self.assertRaises(c.Invalid):
            c.compare("packet", {"unit": SOURCE}, a, b, c.canonical(adjudication(a, b)))
        obj = adjudication(a, b)
        obj["review_sha256"][0] = "wrong"
        with self.assertRaises(c.Invalid):
            c.compare("packet", {"unit": SOURCE}, a, b, c.canonical(obj))


def fixture_rows(number=3):
    rows = []
    for n in range(1, 100):
        pm = f"PMC{n}"
        if s.legacy_split(pm) != "train":
            continue
        raw = f"# Test-only article {n}\n".encode() + b"## Abstract\n### Case presentation\nNot selected.\n## Introduction\nFixture.\n## Case presentation\n" + SOURCE + b"Fixture second paragraph.\n## Discussion\nNot selected.\n"
        provenance = {"pmcid": pm, "doi": f"fixture/{n}", "licence_text": "https://creativecommons.org/licenses/by/4.0/",
                      "canonical_text_sha256": c.digest(raw), "xml_sha256": c.digest(b"test-only XML"),
                      "title": "Test-only article"}
        rows.append({"id": "real-" + pm, "split": "train", "text": raw.decode(), "text_sha256": c.digest(raw), "provenance": provenance})
        if len(rows) == number:
            break
    return rows


def fixture_input(root):
    rows = fixture_rows()
    blobs = {"dataset": gzip.compress(b"".join(c.canonical(r) for r in rows), mtime=0),
             "metadata": c.canonical({"provenance_metadata": {r["provenance"]["pmcid"]: r["provenance"] for r in rows}}),
             "exclusions": c.canonical({"pmcids": {"test_only": ["PMC9999999999"]}})}
    paths, pins = {}, {}
    for key, raw in blobs.items():
        paths[key] = root / key
        paths[key].write_bytes(raw)
        pins[key] = c.digest(raw)
    files, units, _ = s.build(rows, {r["provenance"]["pmcid"]: r["provenance"] for r in rows}, {"PMC9999999999"}, len(rows))
    sources = json.loads(files["sources.json"])
    authority = {"pins": pins, "order": [a["pmcid"] for a in sources], "articles": {}}
    for article in sources:
        pm = article["pmcid"]
        article["attribution"] = {"creators": ["test fixture creator"], "licence": "test only"}
        authority["articles"][pm] = {"source": article, "units": {u["unit_id"]: {k: v for k, v in u.items() if k != "text"}
                                                                 for u in units if u["pmcid"] == pm}}
    return paths, authority


class SelectionTests(unittest.TestCase):
    def test_holdouts_and_exclusions_are_filtered_without_accessing_text(self):
        rows = fixture_rows()
        held = next(f"PMC{n}" for n in range(1, 100) if s.legacy_split(f"PMC{n}") != "train")
        rows.append({"id": "real-" + held, "split": s.legacy_split(held), "provenance": {"pmcid": held}})
        meta = {r["provenance"]["pmcid"]: r["provenance"] for r in rows}
        excluded = rows[0]["provenance"]["pmcid"]
        files, units, counts = s.build(rows, meta, {excluded}, 1)
        self.assertEqual(counts["legacy_holdout_excluded"], 1)
        self.assertEqual(counts["benchmark_id_excluded"], 1)
        self.assertNotIn("Not selected.", units[0]["text"])
        self.assertEqual(files[f"articles/{units[0]['pmcid']}.txt"][units[0]["article_start"]:units[0]["article_end"]], units[0]["text"].encode())

    def test_selection_is_order_independent_and_contains_no_old_labels(self):
        rows = fixture_rows()
        meta = {r["provenance"]["pmcid"]: r["provenance"] for r in rows}
        a = s.build(rows, meta, set(), 2)
        b = s.build(list(reversed(rows)), meta, set(), 2)
        self.assertEqual(a, b)
        self.assertNotIn(b'"facts"', a[0]["sources.json"])
        self.assertEqual(a[2]["confirmatory_test_articles"], 0)

    def test_upstream_search_metadata_is_a_subset_of_derived_record_provenance(self):
        rows = fixture_rows(1)
        pm = rows[0]["provenance"]["pmcid"]
        meta = {pm: {"title": rows[0]["provenance"]["title"], "doi": rows[0]["provenance"]["doi"]}}
        self.assertEqual(s.build(rows, meta, set(), 1)[2]["selected_articles"], 1)
        meta[pm]["title"] = "Different source attribution"
        with self.assertRaises(c.Invalid):
            s.build(rows, meta, set(), 1)

    def test_wrong_split_hash_or_metadata_never_silently_passes(self):
        for field in ("split", "text_sha256", "provenance"):
            rows = fixture_rows(1)
            meta = {r["provenance"]["pmcid"]: copy.deepcopy(r["provenance"]) for r in rows}
            if field == "provenance":
                rows[0][field]["title"] = "changed"
            else:
                rows[0][field] = "changed"
            with self.assertRaises(c.Invalid):
                s.build(rows, meta, set(), 1)

    def test_missing_or_restricted_licence_is_not_redistributed(self):
        for licence in ("Creative Commons without a version URL", "https://creativecommons.org/licenses/by-nc/4.0/",
                        "https://creativecommons.org/licenses/by/4.0/ NonCommercial"):
            rows = fixture_rows(1)
            rows[0]["provenance"]["licence_text"] = licence
            meta = {r["provenance"]["pmcid"]: r["provenance"] for r in rows}
            with self.assertRaises(c.Invalid):
                s.build(rows, meta, set(), 1)

    def test_overlong_paragraphs_are_not_silently_truncated(self):
        with self.assertRaises(c.Invalid):
            s.section(b"## Case presentation\n" + b"x" * 2501)

    def test_duplicate_dois_and_table_lines_do_not_inflate_source_count(self):
        rows = fixture_rows(3)
        for row in rows:
            row["provenance"]["doi"] = "same_fixture_doi"
        meta = {r["provenance"]["pmcid"]: r["provenance"] for r in rows}
        with self.assertRaises(c.Invalid):
            s.build(rows, meta, set(), 2)
        _, _, _, spans = s.section(b"## Clinical Case\nTable: fixture\nA | B\nProse.\n## End\n")
        self.assertEqual(len(spans), 1)


class ApplicationTests(unittest.TestCase):
    def make_packet(self, root):
        paths, authority = fixture_input(root)
        self.authority = authority
        out = root / "packet"
        cli.prepare(**paths, output=out, count=1, authority=authority)
        return out, paths

    def test_packet_is_private_immutable_and_verified_against_whole_sources(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            packet, paths = self.make_packet(root)
            report = cli.main(["validate", str(packet)], authority=self.authority)
            self.assertEqual(report["validated_units"], 2)
            self.assertEqual((packet / "manifest.json").stat().st_mode & 0o777, 0o600)
            self.assertEqual(packet.stat().st_mode & 0o777, 0o700)
            with self.assertRaises(c.Invalid):
                cli.prepare(**paths, output=root / "other", count=1)
            with self.assertRaises(FileExistsError):
                cli.write(packet, {})
            source = next((packet / "articles").iterdir())
            source.write_bytes(b"changed")
            with self.assertRaises(c.Invalid):
                cli.load(packet, authority=self.authority)

    def test_cli_anchor_and_empty_review_export_refusal(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            packet, _ = self.make_packet(root)
            _, _, units, _, _ = cli.load(packet, authority=self.authority)
            key = next(iter(units))
            span = cli.main(["anchor", str(packet), key, "--quote", "α", "--occurrence", "1"], authority=self.authority)
            self.assertGreater(span["article_start"], span["start"])
            args = [str(packet), str(packet / "reviewer_a.json"), str(packet / "reviewer_b.json")]
            report = cli.main(["compare", *args], authority=self.authority)
            self.assertEqual(report["exportable_units"], 0)
            with self.assertRaises(c.Invalid):
                cli.main(["export", *args, str(root / "export")], authority=self.authority)
            self.assertFalse((root / "export").exists())

    def test_completed_exports_keep_reviews_source_exposure_and_absolute_offsets(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            packet, _ = self.make_packet(root)
            packet_sha, _, units, _, _ = cli.load(packet, authority=self.authority)
            for name in ("reviewer_a", "reviewer_b"):
                obj = c.blank(packet_sha, list(units), name)
                obj["reviewer_id"] = name
                obj["attestation"] = dict.fromkeys(sorted(c.ATTESTATIONS), True)
                # One complete unit, one left unstarted: output must not claim
                # complete annotation of the whole article or the whole packet.
                obj["units"][0].update(coverage="complete", frames=[frame()])
                (packet / (name + ".json")).write_bytes(c.canonical(obj))
            result = cli.export(packet, root / "export", packet / "reviewer_a.json", packet / "reviewer_b.json", authority=self.authority)
            self.assertEqual(result["records"], 1)
            row = json.loads((root / "export/records.jsonl").read_text())
            self.assertEqual(row["role"], s.ROLE)
            self.assertEqual(row["source"]["original_split"], "train")
            self.assertGreater(row["frames"][0]["evidence"][0]["article_start"], 0)
            self.assertEqual((root / "export/reviews/reviewer_a.json").read_bytes(), (packet / "reviewer_a.json").read_bytes())

    def test_inventory_and_read_budget_reject_unscoped_or_changed_files(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            packet, _ = self.make_packet(root)
            with self.assertRaises(c.Invalid):
                cli.read(packet / "manifest.json", limit=3)
            p = packet / "manifest.json"
            obj = json.loads(p.read_text())
            obj["files"]["../outside"] = {"sha256": "unused", "bytes": 0}
            p.write_bytes(c.canonical(obj))
            with self.assertRaises(c.Invalid):
                cli.load(packet, authority=self.authority)

    def test_source_authority_is_independent_of_the_packet_inventory(self):
        with tempfile.TemporaryDirectory() as directory:
            packet, _ = self.make_packet(Path(directory))
            alternative = copy.deepcopy(self.authority)
            alternative["pins"]["dataset"] = c.digest(b"different corpus edition")
            with self.assertRaises(c.Invalid):
                cli.load(packet, authority=alternative)
            alternative = copy.deepcopy(self.authority)
            pm = alternative["order"][0]
            alternative["articles"][pm]["source"]["attribution"]["creators"] = ["Different attribution"]
            with self.assertRaises(c.Invalid):
                cli.load(packet, authority=alternative)
            alternative = copy.deepcopy(self.authority)
            first_unit = next(iter(alternative["articles"][pm]["units"].values()))
            first_unit["article_start"] += 1
            with self.assertRaises(c.Invalid):
                cli.load(packet, authority=alternative)

    def test_blank_spreadsheet_import_retains_original_forms_and_stays_pending(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            packet, _ = self.make_packet(root)
            paths = [packet / "reviewer_a" / name for name in ("coverage.csv", "frames.csv", "identity.json")]
            result = cli.main(["import-worksheet", str(packet), *(str(p) for p in paths), str(root / "imported")], authority=self.authority)
            raw = Path(result["review"]).read_bytes()
            packet_sha, _, units, _, _ = cli.load(packet, authority=self.authority)
            _, _, ready = c.review(raw, packet_sha, units)
            self.assertFalse(ready)
            self.assertEqual((root / "imported/frames.csv").read_bytes(), paths[1].read_bytes())


class WorksheetTests(unittest.TestCase):
    def test_csv_roundtrip_preserves_unicode_multiline_and_multiple_evidence(self):
        identity = completed("one")
        identity.pop("units")
        coverage = w.encode(w.COVERAGE, [["unit", "complete", "", "Independent review."]])
        semantic = ["fact", "fixture_subject", "fixture_measurement", "fixture_value", "affirmed", "certain", "unknown", "7", "mM"]
        entries = [["unit", "frame_1", *semantic, "α", "1"], ["unit", "frame_1", *semantic, "7 mM", "0"]]
        raw = w.convert("packet", {"unit": SOURCE}, coverage, w.encode(w.FRAMES, entries), c.canonical(identity))
        _, checked, ready = c.review(raw, "packet", {"unit": SOURCE})
        self.assertTrue(ready)
        self.assertEqual(len(checked["unit"]["frames"][0]["evidence"]), 2)
        multiline = w.encode(["cell"], [["α\nβ,γ"]])
        self.assertEqual(w.decode(multiline, ["cell"])[0]["cell"], "α\nβ,γ")

    def test_wrong_columns_conflicting_frame_fields_and_missing_occurrence_fail(self):
        with self.assertRaises(c.Invalid):
            w.decode(b"wrong\nvalue\n", w.COVERAGE)
        identity = completed("one")
        identity.pop("units")
        coverage = w.encode(w.COVERAGE, [["unit", "complete", "", ""]])
        semantic = ["fact", "fixture_subject", "fixture_measurement", "fixture_value", "affirmed", "certain", "unknown", "7", "mM"]
        entries = [["unit", "frame_1", *semantic, "α 7 mM", "0"]]
        entries.append(["unit", "frame_1", *semantic, "α 7 mM", "1"])
        entries[1][5] = "different_value"
        with self.assertRaises(c.Invalid):
            w.convert("packet", {"unit": SOURCE}, coverage, w.encode(w.FRAMES, entries), c.canonical(identity))
        entries = [entries[0]]
        entries[0][-1] = ""
        with self.assertRaises(c.Invalid):
            w.convert("packet", {"unit": SOURCE}, coverage, w.encode(w.FRAMES, entries), c.canonical(identity))


if __name__ == "__main__":
    unittest.main()
