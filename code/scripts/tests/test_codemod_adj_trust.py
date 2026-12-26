from __future__ import annotations

import contextlib
import importlib
import io
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS_DIR))

codemod = importlib.import_module("codemod_adj_trust")


def rewritten(text: str, **options: bool) -> str:
    return codemod.rewrite(text, **options)[0]


def run(*argv: str) -> int:
    with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(
        io.StringIO()
    ):
        return codemod.main(list(argv))


class RewriteTests(unittest.TestCase):
    def test_tiers_and_the_renamed_value(self) -> None:
        for word in ("authoritative", "empirical", "inferred", "unattributed", "x_1"):
            self.assertEqual(rewritten(f"trust {word}"), f"@trust({word})")
        self.assertEqual(rewritten("trust consensus"), "@trust(secondary)")

    def test_every_other_byte_is_preserved(self) -> None:
        text = (
            '% trust consensus "\r\n'
            'relate a(b)\r\n\tsource "trust consensus\r\n \\" trust x" trust \t consensus}  % trust me\r\n'
            "row (é) {trust inferred}"
        ).replace("row (é)", 'row (x) % é\r\n source "é"')
        expected = text.replace('" trust \t consensus}', '" @trust(secondary)}').replace(
            "{trust inferred}", "{@trust(inferred)}"
        )
        self.assertEqual(rewritten(text), expected)

    def test_idempotent_and_annotation_words_are_left_alone(self) -> None:
        text = "@trust(consensus) @er::trust @a(trust) @p::a(trust) $trust entrust trust_x"
        self.assertEqual(rewritten(text), text)
        once = rewritten("trust consensus trust empirical")
        self.assertEqual(rewritten(once), once)

    def test_the_word_after_an_ordinary_parenthesis_is_not_an_annotation(self) -> None:
        with self.assertRaises(codemod.Refused):
            codemod.rewrite("row (trust)")

    def test_held_consensus_stays_and_other_tiers_still_move(self) -> None:
        text, count, held = codemod.rewrite(
            "trust consensus\ntrust inferred\n", hold_consensus=True
        )
        self.assertEqual(text, "trust consensus\n@trust(inferred)\n")
        self.assertEqual((count, held), (1, 1))

    def test_multi_society_renames_only_consensus(self) -> None:
        text, count, held = codemod.rewrite(
            'source "trust consensus" trust consensus}  % trust consensus\n'
            "trust authoritative\n@trust(consensus)\n",
            multi_society=True,
        )
        self.assertEqual(
            text,
            'source "trust consensus" @multi_society}  % trust consensus\n'
            "@trust(authoritative)\n@trust(consensus)\n",
        )
        self.assertEqual((count, held), (2, 0))
        self.assertEqual(codemod.rewrite(text, multi_society=True), (text, 0, 0))

    def test_consensus_cannot_be_both_held_and_marked(self) -> None:
        with self.assertRaises(codemod.Refused):
            codemod.rewrite("trust consensus", hold_consensus=True, multi_society=True)

    def test_refuses_what_it_cannot_parse(self) -> None:
        for text in (
            "trust",
            "trust ",
            "trust\nauthoritative",
            "trust % why\n authoritative",
            "trust \r\n authoritative",
            'trust "authoritative"',
            "trust 3",
            'source "unterminated trust x',
            "Trust x",
            "trust x ;",
            "\ufefftrust x",
        ):
            with self.subTest(text=text), self.assertRaises(codemod.Refused):
                codemod.rewrite(text)


class CommandTests(unittest.TestCase):
    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def write(self, name: str, data: bytes) -> Path:
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        return path

    def test_check_then_rewrite_then_clean(self) -> None:
        path = self.write("a/b.adj", b"trust consensus\r\n")
        self.assertEqual(run("--check", str(self.root)), 1)
        self.assertEqual(path.read_bytes(), b"trust consensus\r\n")
        self.assertEqual(run(str(self.root)), 0)
        self.assertEqual(path.read_bytes(), b"@trust(secondary)\r\n")
        self.assertEqual(run("--check", str(self.root)), 0)

    def test_one_refusal_writes_nothing(self) -> None:
        good = self.write("a.adj", b"trust inferred\n")
        for bad in (b"trust\n", b"\xff\n"):
            self.write("b.adj", bad)
            self.assertEqual(run(str(self.root)), 2)
            self.assertEqual(good.read_bytes(), b"trust inferred\n")

    def test_hold_and_skip(self) -> None:
        held = self.write("held.adj", b"trust consensus\n")
        skipped = self.write("cas/x.adj", b"trust inferred\n")
        self.assertEqual(
            run("--hold", str(held), "--skip", str(self.root / "cas"), str(self.root)), 0
        )
        self.assertEqual(held.read_bytes(), b"trust consensus\n")
        self.assertEqual(skipped.read_bytes(), b"trust inferred\n")

    def test_a_misspelled_hold_or_path_is_refused(self) -> None:
        path = self.write("a.adj", b"trust consensus\n")
        self.assertEqual(run("--hold", str(self.root / "nope.adj"), str(path)), 2)
        self.assertEqual(run(str(self.root / "nope")), 2)
        self.assertEqual(path.read_bytes(), b"trust consensus\n")

    def test_a_skip_that_protects_nothing_writes_nothing(self) -> None:
        path = self.write("cas/x.adj", b"trust inferred\n")
        self.write("empty/notes.txt", b"")
        for skip in ("csa", "cas/y.adj", "empty"):
            with self.subTest(skip=skip):
                self.assertEqual(
                    run("--skip", str(self.root / skip), str(self.root)), 2
                )
                self.assertEqual(path.read_bytes(), b"trust inferred\n")

    def test_a_skip_outside_the_processed_paths_is_refused(self) -> None:
        inside = self.write("in/a.adj", b"trust inferred\n")
        outside = self.write("out/b.adj", b"trust inferred\n")
        self.assertEqual(run("--skip", str(outside), str(self.root / "in")), 2)
        self.assertEqual(inside.read_bytes(), b"trust inferred\n")

    def test_each_skipped_symlinked_file_is_reported(self) -> None:
        target = self.write("outside/t.adj", b"trust inferred\n")
        (self.root / "in").mkdir()
        link = self.root / "in" / "link.adj"
        dangling = self.root / "in" / "dangling.adj"
        link.symlink_to(target)
        dangling.symlink_to(self.root / "gone.adj")
        errors = io.StringIO()
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(
            errors
        ):
            self.assertEqual(codemod.main([str(self.root / "in")]), 0)
        for name in (link, dangling):
            self.assertIn(f"skipped symlinked file: {name}\n", errors.getvalue())
        self.assertEqual(target.read_bytes(), b"trust inferred\n")

    def test_multi_society_applies_to_the_named_files_only(self) -> None:
        named = self.write("a.adj", b"trust consensus\n")
        other = self.write("b.adj", b"trust consensus\n")
        self.assertEqual(run("--multi-society", str(named), str(self.root)), 0)
        self.assertEqual(named.read_bytes(), b"@multi_society\n")
        self.assertEqual(other.read_bytes(), b"@trust(secondary)\n")

    def test_a_bad_multi_society_name_writes_nothing(self) -> None:
        path = self.write("a.adj", b"trust consensus\n")
        for argv in (
            ("--multi-society", str(self.root / "nope.adj")),
            ("--multi-society", str(path), "--hold", str(path)),
        ):
            with self.subTest(argv=argv):
                self.assertEqual(run(*argv, str(path)), 2)
                self.assertEqual(path.read_bytes(), b"trust consensus\n")


if __name__ == "__main__":
    unittest.main()
