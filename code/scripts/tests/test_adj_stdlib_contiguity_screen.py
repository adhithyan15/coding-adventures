"""Tests for the ADJ stdlib provenance contiguity screen.

Every behavioural claim is tested with a known-positive AND a known-negative
input whose outcomes must differ (lessons.d: a filter proven only on a quiet
input has not been observed working).
"""

from __future__ import annotations

import hashlib
import importlib
import io
import json
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS_DIR))

screen = importlib.import_module("adj_stdlib_contiguity_screen")

CLOUD_HTML = (
    b"<p>The three main types of <em>high clouds</em> are </span>"
    b'<font color="#0000ff"><span style="x">cirrus</span></font>'
    b'<span style="y">, </span>cirrostratus, and cirrocumulus.</p>'
    b"<p>Second&nbsp;paragraph &amp; more.</p><script>var hidden = 1;</script>"
)


def pinned(data: bytes, media: str = "text/html; charset=utf-8"):
    return screen.PinnedSource(data, media, "test")


def judge(span: str, page: bytes = CLOUD_HTML, media: str = "text/html") -> str:
    store = screen.DictStore({"L": pinned(page, media)})
    return screen.judge_span(screen.Span("t", 1, span, ("L",)), store).status


class ExtractionTests(unittest.TestCase):
    def test_escaped_quote_is_part_of_the_span(self) -> None:
        spans = screen.extract_spans(
            "t", 'table x {\n source "known as the \\"abs\\" muscle"\n locator "L"\n}'
        )
        self.assertEqual([s.text for s in spans], ['known as the "abs" muscle'])

    def test_unterminated_escaped_quote_is_a_lex_error_not_a_truncation(self) -> None:
        with self.assertRaises(screen.AdjLexError):
            screen.extract_spans("t", 'table x {\n source "oops \\"\n}')

    def test_comments_and_braces_in_strings_are_ignored(self) -> None:
        text = '% source "in a comment"\ntable x {\n source "a } % b"\n locator "L"\n}'
        spans = screen.extract_spans("t", text)
        self.assertEqual([s.text for s in spans], ["a } % b"])

    def test_row_locator_overrides_table_locator(self) -> None:
        spans = screen.extract_spans(
            "t",
            'table x {\n row (a) {\n source "one"\n locator "ROW"\n }\n'
            ' row (b) { source "two" }\n source "three"\n locator "TABLE"\n}',
        )
        self.assertEqual(
            {s.text: s.locators for s in spans},
            {"one": ("ROW",), "two": ("TABLE",), "three": ("TABLE",)},
        )

    def test_span_without_locator_is_reported_with_none(self) -> None:
        spans = screen.extract_spans("t", 'table x {\n source "orphan"\n}')
        self.assertEqual(spans[0].locators, ())

    def test_line_numbers_survive_multiline_strings(self) -> None:
        spans = screen.extract_spans("t", 'table x {\n source "a\nb"\n source "c"\n}')
        self.assertEqual([(s.text, s.line) for s in spans], [("a\nb", 2), ("c", 4)])

    def test_unbalanced_braces_raise(self) -> None:
        with self.assertRaises(screen.AdjLexError):
            screen.extract_spans("t", "table x {")
        with self.assertRaises(screen.AdjLexError):
            screen.extract_spans("t", "}")

    def test_unknown_escape_is_kept_verbatim(self) -> None:
        self.assertEqual(screen.unquote(r"a\xb\n"), "a\\xb\n")


class JudgementTests(unittest.TestCase):
    def test_contiguous_span_passes_exact(self) -> None:
        self.assertEqual(
            judge("cirrus, cirrostratus, and cirrocumulus."), "contiguous_exact"
        )

    def test_reordered_span_fails(self) -> None:
        self.assertEqual(
            judge("cirrocumulus, cirrostratus, and cirrus."), "non_contiguous"
        )

    def test_span_with_a_gap_fails(self) -> None:
        self.assertEqual(judge("The three main types of cirrus"), "non_contiguous")

    def test_14752_inline_tags_do_not_become_breaks(self) -> None:
        # Pass: the page's text content really is "...are cirrus, cirrostratus".
        self.assertEqual(
            judge("high clouds are cirrus, cirrostratus"), "contiguous_exact"
        )
        # Fail: the string a tag-as-break extractor would have manufactured.
        self.assertEqual(
            judge("high clouds are cirrus , cirrostratus"), "non_contiguous"
        )

    def test_block_tags_do_break_lines(self) -> None:
        # Across </p><p> only a whitespace-collapsed match is possible.
        self.assertEqual(
            judge("cirrocumulus. Second paragraph & more."), "contiguous_whitespace"
        )
        self.assertEqual(judge("cirrocumulus.Second paragraph"), "non_contiguous")

    def test_script_text_is_not_page_text(self) -> None:
        self.assertEqual(judge("var hidden = 1;"), "non_contiguous")

    def test_entities_are_decoded(self) -> None:
        self.assertEqual(judge("paragraph & more."), "contiguous_exact")

    def test_nbsp_needs_the_whitespace_tier(self) -> None:
        self.assertEqual(judge("Second paragraph"), "contiguous_whitespace")
        self.assertEqual(judge("Second\u00a0paragraph"), "contiguous_exact")

    def test_elision_requires_every_segment_in_order(self) -> None:
        self.assertEqual(judge("The three ... cirrostratus"), "contiguous_elided")
        self.assertEqual(judge("cirrostratus … The three"), "non_contiguous")

    def test_plain_text_pages_are_supported(self) -> None:
        self.assertEqual(
            judge("beta gamma", b"alpha beta gamma", "text/plain"), "contiguous_exact"
        )
        self.assertEqual(
            judge("gamma beta", b"alpha beta gamma", "text/plain"), "non_contiguous"
        )

    def test_unsupported_media_is_unscreened_never_pass(self) -> None:
        self.assertEqual(
            judge("x", b"%PDF-1.4", "application/pdf"), "unscreened_bad_bytes"
        )

    def test_undecodable_bytes_are_unscreened(self) -> None:
        self.assertEqual(
            judge("x", b"\xff\xfe\x00", "text/plain; charset=utf-8"),
            "unscreened_bad_bytes",
        )

    def test_missing_bytes_and_missing_locator_are_unscreened(self) -> None:
        store = screen.DictStore({})
        self.assertEqual(
            screen.judge_span(screen.Span("t", 1, "x", ("L",)), store).status,
            "unscreened_no_bytes",
        )
        self.assertEqual(
            screen.judge_span(screen.Span("t", 1, "x", ()), store).status,
            "unscreened_no_locator",
        )

    def test_any_pinned_locator_may_carry_the_span(self) -> None:
        store = screen.DictStore(
            {
                "A": pinned(b"nope", "text/plain"),
                "B": pinned(b"yes it is", "text/plain"),
            }
        )
        span = screen.Span("t", 1, "yes it", ("A", "B"))
        self.assertEqual(screen.judge_span(span, store).status, "contiguous_exact")


class CasStoreTests(unittest.TestCase):
    def write_cas(self, root: Path, body: bytes, claimed: str | None = None) -> str:
        digest = hashlib.sha256(body).hexdigest()
        receipt = {
            "kind": "fetch_receipt",
            "locator": "https://example.test/page",
            "status": 200,
            "media_type": "text/plain",
            "body_sha256": claimed or digest,
        }
        raw = json.dumps(receipt).encode()
        rd = hashlib.sha256(raw).hexdigest()
        for name, data in ((rd, raw), (digest, body)):
            path = root / "objects" / name[:2] / name[2:]
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        return digest

    def test_receipt_resolves_to_hash_checked_body(self) -> None:
        with tempfile.TemporaryDirectory() as d:
            self.write_cas(Path(d), b"hello world")
            found = screen.CasStore(Path(d)).lookup("https://example.test/page")
            self.assertIsNotNone(found)
            self.assertEqual(found.data, b"hello world")

    def test_body_that_fails_its_hash_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            real = hashlib.sha256(b"hello").hexdigest()
            self.write_cas(root, b"hello")
            # Tamper with the stored body: same path, different bytes.
            (root / "objects" / real[:2] / real[2:]).write_bytes(b"tampered")
            store = screen.CasStore(root)
            self.assertIsNone(store.lookup("https://example.test/page"))
            self.assertIn("https://example.test/page", store.rejected)

    def test_missing_cas_is_an_empty_store(self) -> None:
        with tempfile.TemporaryDirectory() as d:
            self.assertIsNone(screen.CasStore(Path(d) / "absent").lookup("x"))


class HardeningTests(unittest.TestCase):
    """Fail-closed behaviour from the security review of #14444."""

    def make_report(self, **kw):
        verdicts = [
            screen.Verdict("l", 1, st, ("L",), "", "x") for st in kw.pop("statuses")
        ]
        return screen.Report(5, 5, {}, verdicts, [], kw.pop("rejected", {}))

    def test_rejected_pin_has_its_own_exit_code(self) -> None:
        r = self.make_report(statuses=["contiguous_exact"], rejected={"L": "x"})
        self.assertEqual(screen.exit_code(r), 5)

    def test_mostly_unscreened_is_non_zero(self) -> None:
        r = self.make_report(
            statuses=["contiguous_exact"] + ["unscreened_no_bytes"] * 9
        )
        self.assertEqual(screen.exit_code(r), 6)
        self.assertEqual(screen.exit_code(r, max_unscreened_fraction=0.95), 0)

    def test_min_screened_threshold(self) -> None:
        r = self.make_report(statuses=["contiguous_exact"] * 3)
        self.assertEqual(screen.exit_code(r, min_screened=4), 6)
        self.assertEqual(screen.exit_code(r, min_screened=3), 0)

    def test_all_unscreened_stays_exit_4(self) -> None:
        r = self.make_report(statuses=["unscreened_no_bytes"] * 3)
        self.assertEqual(screen.exit_code(r), 4)

    def test_text_summary_warns_on_unscreened_and_rejected(self) -> None:
        r = self.make_report(
            statuses=["contiguous_exact", "unscreened_no_bytes"], rejected={"L": "why"}
        )
        text = screen.render_text(r, 5)
        self.assertIn("WARNING: 1 of 2 spans UNSCREENED", text)
        self.assertIn("CAS pin(s) REJECTED", text)

    def test_cap_makes_oversize_bodies_unscreened(self) -> None:
        store = screen.DictStore({"L": pinned(b"alpha beta", "text/plain")})
        span = screen.Span("t", 1, "alpha", ("L",))
        self.assertEqual(screen.judge_span(span, store).status, "contiguous_exact")
        self.assertEqual(
            screen.judge_span(span, store, max_body_bytes=5).status,
            "unscreened_bad_bytes",
        )

    def test_page_text_is_extracted_once_per_locator(self) -> None:
        store = screen.DictStore({"L": pinned(b"alpha beta", "text/plain")})
        cache: dict = {}
        calls = []
        original = screen.source_text
        screen.source_text = lambda p, m=0: calls.append(1) or original(p)
        try:
            for _ in range(3):
                screen.judge_span(screen.Span("t", 1, "beta", ("L",)), store, cache)
        finally:
            screen.source_text = original
        self.assertEqual(len(calls), 1)

    def test_self_closing_skip_tags_do_not_swallow_the_page(self) -> None:
        html = b"<p>before</p><script/><template/><p>after</p><script>hidden</script>"
        self.assertEqual(judge("after", html), "contiguous_exact")
        self.assertEqual(judge("hidden", html), "non_contiguous")

    def test_map_validation(self) -> None:
        with self.assertRaises(screen.MapError):
            screen.MapStore({"a": 3}, Path("."))  # type: ignore[dict-item]
        with self.assertRaises(screen.MapError):
            screen.MapStore(["a"], Path("."))  # type: ignore[arg-type]


class CasHardeningTests(CasStoreTests):
    def put(self, root: Path, name_seed: str, receipt: dict) -> None:
        raw = json.dumps(receipt).encode()
        h = hashlib.sha256(raw + name_seed.encode()).hexdigest()
        path = root / "objects" / h[:2] / h[2:]
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(raw)

    def receipt(self, digest: str, locator: str = "https://example.test/page") -> dict:
        return {
            "kind": "fetch_receipt",
            "locator": locator,
            "status": 200,
            "media_type": "text/plain",
            "body_sha256": digest,
        }

    def test_traversal_and_absolute_digests_are_rejected(self) -> None:
        for bad in ("../" * 20 + "etc/passwd", "/etc/passwd", "AB" * 32, "ab" * 31):
            with self.subTest(bad=bad), tempfile.TemporaryDirectory() as d:
                self.put(Path(d), "x", self.receipt(bad))
                store = screen.CasStore(Path(d))
                self.assertIsNone(store.lookup("https://example.test/page"))
                self.assertIn("https://example.test/page", store.rejected)

    def test_conflicting_receipts_are_rejected_not_sorted(self) -> None:
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            a = self.write_cas(root, b"first body")
            b = self.write_cas(root, b"second body")
            self.assertNotEqual(a, b)
            store = screen.CasStore(root)
            self.assertIsNone(store.lookup("https://example.test/page"))
            self.assertIn("conflicting", store.rejected["https://example.test/page"])

    def test_tampered_body_drives_exit_code_5(self) -> None:
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            facts = root / screen.FACTS_DIR
            facts.mkdir(parents=True)
            (facts / "a.adj").write_text(
                'table t {\n source "hello"\n locator "https://example.test/page"\n}\n',
                encoding="utf-8",
            )
            cas = root / screen.CAS_DIR
            digest = self.write_cas(cas, b"hello world")
            (cas / "objects" / digest[:2] / digest[2:]).write_bytes(b"tampered")
            out = io.StringIO()
            with redirect_stdout(out):
                code = screen.main(["--root", d, "--min-libraries", "1"])
            self.assertEqual(code, 5)
            self.assertIn("REJECTED", out.getvalue())


class SnapshotMapCliTests(unittest.TestCase):
    def test_bad_map_is_a_usage_error_not_a_finding(self) -> None:
        with tempfile.TemporaryDirectory() as d:
            m = Path(d) / "map.json"
            m.write_text('{"L": 3}', encoding="utf-8")
            err = io.StringIO()
            with redirect_stderr(err), redirect_stdout(io.StringIO()):
                code = screen.main(["--root", d, "--snapshot-map", str(m)])
            self.assertEqual(code, 7)
            m.write_text("not json", encoding="utf-8")
            with redirect_stderr(io.StringIO()), redirect_stdout(io.StringIO()):
                self.assertEqual(
                    screen.main(["--root", d, "--snapshot-map", str(m)]), 7
                )


class GuardTests(unittest.TestCase):
    LIB = 'table t {\n source "alpha beta"\n locator "L"\n}\n'

    def libs(self, n: int) -> dict[str, str]:
        return {f"lib{i}.adj": self.LIB for i in range(n)}

    def test_control_arms_pass_and_report_names(self) -> None:
        self.assertGreaterEqual(len(screen.run_control_arms()), 8)

    def test_control_arms_trip_when_the_screen_cannot_tell_pairs_apart(self) -> None:
        original = screen.judge_text
        screen.judge_text = lambda span, page, flat=None: (
            "contiguous_exact"
        )  # always-pass bug
        try:
            with self.assertRaises(screen.GuardTripped):
                screen.run_control_arms()
        finally:
            screen.judge_text = original

    def test_wrong_root_is_refused_not_reported_as_zero_findings(self) -> None:
        with self.assertRaises(screen.GuardTripped):
            screen.screen_library_texts(self.libs(3), screen.DictStore({}))
        with self.assertRaises(screen.GuardTripped):
            screen.screen_library_texts({}, screen.DictStore({}), min_libraries=0)

    def test_unscreened_is_not_a_pass_and_gives_no_verdict(self) -> None:
        report = screen.screen_library_texts(
            self.libs(5), screen.DictStore({}), min_libraries=5
        )
        j = report.as_json()
        self.assertEqual((j["passing"], j["failing"], j["unscreened"]), (0, 0, 5))
        self.assertEqual(screen.exit_code(report), 4)

    def test_pass_and_fail_counts_and_exit_codes(self) -> None:
        store = screen.DictStore({"L": pinned(b"alpha beta", "text/plain")})
        ok = screen.screen_library_texts(self.libs(5), store, min_libraries=5)
        self.assertEqual((ok.as_json()["passing"], screen.exit_code(ok)), (5, 0))
        libs = self.libs(4)
        libs["bad.adj"] = 'table t {\n source "beta alpha"\n locator "L"\n}\n'
        bad = screen.screen_library_texts(libs, store, min_libraries=5)
        self.assertEqual((bad.as_json()["failing"], screen.exit_code(bad)), (1, 1))
        self.assertEqual(bad.as_json()["findings"][0]["library"], "bad.adj")

    def test_unparsable_file_blocks_the_verdict(self) -> None:
        store = screen.DictStore({"L": pinned(b"alpha beta", "text/plain")})
        libs = self.libs(5)
        libs["broken.adj"] = "table t {"
        report = screen.screen_library_texts(libs, store, min_libraries=5)
        self.assertEqual(screen.exit_code(report), 3)
        self.assertIn("broken.adj", report.unparsed)


class CliTests(unittest.TestCase):
    def run_main(self, *argv: str) -> tuple[int, str, str]:
        out, err = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            code = screen.main(list(argv))
        return code, out.getvalue(), err.getvalue()

    def test_wrong_root_refuses_with_exit_2(self) -> None:
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / screen.FACTS_DIR).mkdir(parents=True)
            code, _, err = self.run_main("--root", d)
            self.assertEqual(code, 2)
            self.assertIn("REFUSED", err)

    def test_end_to_end_over_a_temp_repo_with_a_snapshot_map(self) -> None:
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            facts = root / screen.FACTS_DIR
            facts.mkdir(parents=True)
            (facts / "a.adj").write_text(
                'table t {\n row (x) { source "good span" }\n row (y) { source "bad span" }\n locator "https://e.test/p"\n}\n',
                encoding="utf-8",
            )
            (facts / "b.adj").write_text(
                'table t {\n source "unpinned"\n locator "https://e.test/q"\n}\n',
                encoding="utf-8",
            )
            snaps = root / "snaps"
            snaps.mkdir()
            (snaps / "p.html").write_text(
                "<b>good</b> <i>span</i> here", encoding="utf-8"
            )
            (snaps / "map.json").write_text(
                json.dumps({"https://e.test/p": "p.html"}), encoding="utf-8"
            )
            code, out, _ = self.run_main(
                "--root",
                d,
                "--min-libraries",
                "2",
                "--format",
                "json",
                "--snapshot-map",
                str(snaps / "map.json"),
            )
            report = json.loads(out)
            self.assertEqual(code, 1)
            self.assertEqual(
                (report["passing"], report["failing"], report["unscreened"]), (1, 1, 1)
            )
            self.assertEqual(report["unscreened_locators"], ["https://e.test/q"])
            self.assertEqual(report["findings"][0]["span"], "bad span")

    def test_real_stdlib_accounting_is_complete(self) -> None:
        """Every span gets exactly one status; no file fails to lex."""
        root = SCRIPTS_DIR.parents[1]
        code, out, _ = self.run_main("--root", str(root), "--format", "json")
        report = json.loads(out)
        self.assertNotEqual(code, 2)
        self.assertEqual(report["unparsed_files"], {})
        self.assertEqual(sum(report["by_status"].values()), report["spans"])
        self.assertEqual(
            report["passing"] + report["failing"] + report["unscreened"],
            report["spans"],
        )


if __name__ == "__main__":
    unittest.main()
