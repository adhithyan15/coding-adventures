"""Tests for `portfolio_privacy_lint.py`.

The fixtures are assembled from fragments at run time.  That keeps this test
file itself free of home paths, e-mail addresses and benchmark names, so a lint
run over the whole repository would not trip on its own tests.
"""

from __future__ import annotations

import os
import sys
import tempfile
import unittest
from io import StringIO
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import portfolio_privacy_lint as ppl

USERS = "/" + "Users" + "/alice/project"
HOME = "/" + "home" + "/bob/.ssh"
WIN = "C:" + "\\" + "Users" + "\\carol\\Desktop"
WIN_FWD = "D:" + "/" + "Users" + "/dave/x"
AT = "@"


def rules(findings) -> list[str]:
    return [f.rule for f in findings]


class PatternTests(unittest.TestCase):
    def scan(self, text, wordlist=None):
        return ppl.scan_text("f.md", text, wordlist)

    def test_clean_text(self):
        self.assertEqual(self.scan("Nothing to see here.\nUse /usr/bin and ~/src."), [])

    def test_home_paths(self):
        for p in (USERS, HOME, WIN, WIN_FWD):
            with self.subTest(p):
                self.assertEqual(rules(self.scan(f"see {p} for details")), ["PV-01"])

    def test_bare_directory_name_is_not_a_path(self):
        self.assertEqual(self.scan("the /" + "Users" + "/ folder"), [])

    def test_email_flagged(self):
        self.assertEqual(rules(self.scan(f"mail jane.doe{AT}corp.io now")), ["PV-02"])

    def test_email_allowlist(self):
        ok = (f"noreply{AT}anthropic.com", f"NoReply{AT}Anthropic.com", f"a{AT}example.com",
              f"a{AT}example.org", f"a{AT}mail.example.com")
        for e in ok:
            with self.subTest(e):
                self.assertEqual(self.scan(f"x {e} y"), [])
        for e in (f"other{AT}anthropic.com", f"a{AT}notexample.com", f"a{AT}example.com.evil.io"):
            with self.subTest(e):
                self.assertEqual(rules(self.scan(e)), ["PV-02"])

    def test_version_specs_are_not_emails(self):
        # name@version is how npm, Go modules and lock files pin packages; the
        # domain part has no alphabetic top-level label, so it is not an address.
        for spec in (f"left-pad{AT}1.2.3", f"pkg{AT}v2.0.1", f"@scope/pkg{AT}10.4.0",
                     f"lib{AT}1.2.3-beta.4", f"n{AT}1.2.3"):
            with self.subTest(spec):
                self.assertEqual(self.scan(f"install {spec} now"), [])

    def test_email_with_numeric_labels_still_flagged(self):
        for e in (f"ops{AT}10.mail.io", f"a{AT}b.example", f"x{AT}host-1.co"):
            with self.subTest(e):
                self.assertEqual(rules(self.scan(e)), ["PV-02"])

    def test_deny_list_each_term(self):
        terms = ["Humanity's Last Exam", "Humanity\u2019s Last Exam", "HLE", "MedQA", "SimpleQA",
                 "TruthfulQA", "medqa", "simpleqa", "truthfulqa", "hle", "HUMANITY'S LAST EXAM"]
        for t in terms:
            with self.subTest(t):
                self.assertEqual(rules(self.scan(f"scores on {t} improved")), ["PV-04"])

    def test_deny_list_is_whole_word(self):
        for text in ("schedule", "whistle HLEX", "xMedQA", "SimpleQAs", "TruthfulQAx", "handle"):
            with self.subTest(text):
                self.assertEqual(self.scan(text), [])
        self.assertEqual(rules(self.scan("MedQA-USMLE split")), ["PV-04"])

    def test_wordlist_whole_word_case_insensitive_and_literal(self):
        wl = [(3, ppl.re.compile(r"(?<!\w)Acme\.Co(?!\w)", ppl.re.IGNORECASE))]
        out = self.scan("we met acme.co today\nAcmeXCo not a match", wl)
        self.assertEqual(rules(out), ["PV-03"])
        self.assertEqual(out[0].line, 1)
        self.assertNotIn("acme", str(out[0]).lower())  # the term is never echoed
        self.assertIn("list line 3", str(out[0]))

    def test_allow_marker_skips_line(self):
        self.assertEqual(self.scan(f"{USERS} privacy-lint: allow"), [])
        self.assertEqual(len(self.scan(f"{USERS}\n{USERS}")), 2)

    def test_multiple_findings_and_line_numbers(self):
        out = self.scan(f"ok\n{USERS} and x{AT}y.io\nMedQA")
        self.assertEqual([(f.line, f.rule) for f in out], [(2, "PV-01"), (2, "PV-02"), (3, "PV-04")])

    def test_finding_str(self):
        self.assertEqual(str(ppl.Finding("a", 4, "PV-01", "m")), "a:4: [PV-01] m")


class WordlistFileTests(unittest.TestCase):
    def test_parse(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "w.txt"
            p.write_text("# comment\n\nAlpha Beta\n  gamma  \n", encoding="utf-8")
            wl = ppl.load_wordlist(str(p))
        self.assertEqual([n for n, _ in wl], [3, 4])
        self.assertTrue(wl[0][1].search("an alpha beta here"))
        self.assertIsNone(wl[1][1].search("gammas"))

    def test_unreadable(self):
        with self.assertRaises(OSError):
            ppl.load_wordlist("/nonexistent/wordlist")


class FileWalkTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.root = Path(self._tmp.name) / "site"
        self.root.mkdir()

    def write(self, rel, content: bytes | str):
        p = self.root / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        if isinstance(content, str):
            p.write_text(content, encoding="utf-8")
        else:
            p.write_bytes(content)
        return p

    def test_walk_scans_text_skips_binary_big_nonutf8_and_vcs(self):
        self.write("a/page.html", f"<p>{USERS}</p>")
        self.write("img.png", b"\x89PNG\0" + USERS.encode())
        self.write("latin1.txt", b"\xff\xfe" + USERS.encode())
        self.write(".git/config", USERS)
        self.write("node_modules/x/index.js", USERS)
        big = self.write("big.txt", "a" * 100)
        with mock.patch.object(ppl, "MAX_BYTES", 50):
            findings, scanned = ppl.lint_paths([self.root])
        self.assertEqual(scanned, 1)  # only a/page.html; big.txt over cap
        self.assertEqual(rules(findings), ["PV-01"])
        self.assertTrue(big.exists())

    def test_symlinks_not_followed(self):
        outside = Path(self._tmp.name) / "outside"
        outside.mkdir()
        (outside / "leak.txt").write_text(USERS, encoding="utf-8")
        os.symlink(outside, self.root / "linked-dir")
        os.symlink(outside / "leak.txt", self.root / "linked-file.txt")
        findings, scanned = ppl.lint_paths([self.root])
        self.assertEqual((findings, scanned), ([], 0))

    def test_file_argument_and_unreadable(self):
        f = self.write("one.txt", "MedQA")
        findings, scanned = ppl.lint_paths([f])
        self.assertEqual((rules(findings), scanned), (["PV-04"], 1))
        with mock.patch.object(Path, "read_bytes", side_effect=OSError):
            self.assertEqual(ppl.read_text_file(f), None)


class MainTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.root = Path(self._tmp.name)

    def run_main(self, argv, env=None):
        with mock.patch("sys.stdout", new=StringIO()) as out, mock.patch("sys.stderr", new=StringIO()) as err:
            code = ppl.main(argv, environ=env or {})
        return code, out.getvalue(), err.getvalue()

    def test_clean_run_notes_missing_wordlist(self):
        (self.root / "a.md").write_text("fine", encoding="utf-8")
        code, out, _ = self.run_main([str(self.root)])
        self.assertEqual(code, 0)
        self.assertIn("1 file(s)", out)
        self.assertIn("wordlist not checked", out)

    def test_findings_exit_1(self):
        (self.root / "a.md").write_text(f"hi {HOME}", encoding="utf-8")
        code, _, err = self.run_main([str(self.root)])
        self.assertEqual(code, 1)
        self.assertIn("PV-01", err)

    def test_missing_path_exit_2(self):
        code, _, err = self.run_main([str(self.root / "nope")])
        self.assertEqual(code, 2)
        self.assertIn("no such path", err)

    def test_private_wordlist_used_and_not_echoed(self):
        wl = self.root / "words.txt"
        wl.write_text("Zebracorp\n", encoding="utf-8")
        page = self.root / "site"
        page.mkdir()
        (page / "p.md").write_text("we love zebracorp", encoding="utf-8")
        env = {ppl.WORDLIST_ENV: str(wl)}
        code, out, err = self.run_main([str(page)], env)
        self.assertEqual(code, 1)
        self.assertIn("PV-03", err)
        self.assertNotIn("zebracorp", (out + err).lower())
        (page / "p.md").write_text("clean", encoding="utf-8")
        code, out, _ = self.run_main([str(page)], env)
        self.assertEqual(code, 0)
        self.assertNotIn("wordlist not checked", out)

    def test_unreadable_wordlist_fails_closed_without_echoing_path(self):
        (self.root / "a.md").write_text("fine", encoding="utf-8")
        secret = str(self.root / "secret-name-list.txt")
        code, out, err = self.run_main([str(self.root)], {ppl.WORDLIST_ENV: secret})
        self.assertEqual(code, 2)
        self.assertNotIn("secret-name-list", out + err)

    def test_non_utf8_wordlist_fails_closed(self):
        wl = self.root / "w.txt"
        wl.write_bytes(b"\xff\xfe\xfa")
        code, _, _ = self.run_main([str(wl)], {ppl.WORDLIST_ENV: str(wl)})
        self.assertEqual(code, 2)

    def test_default_environ_is_os_environ(self):
        (self.root / "a.md").write_text("fine", encoding="utf-8")
        with mock.patch.dict(os.environ, {}, clear=False), mock.patch("sys.stdout", new=StringIO()):
            os.environ.pop(ppl.WORDLIST_ENV, None)
            self.assertEqual(ppl.main([str(self.root)]), 0)


if __name__ == "__main__":
    unittest.main()
