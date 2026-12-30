"""Unit tests and negative controls for the sharded-changelog check (CI-S20).

Everything runs against in-memory fakes: a repository is a dict of paths, and
the git adapter is fed canned command output. No test starts git. Only the
tests of the guarded writer touch the file system, in a temporary directory.
"""

from __future__ import annotations

import sys
import tempfile
import unittest
import hashlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import changelog_shard_core as core
import changelog_shard_policy as policy

PKG = "code/packages/go/foo"
OLD = "code/packages/go/old"
DUP = "code/packages/go/dup"
LINK = "120000"


def baseline(*lines: str) -> str:
    return "# comment\n\n" + "".join(f"{x}\n" for x in lines)


def clean_tree() -> dict[str, object]:
    """A tree that passes: one tidy, one baselined repeat, one monolith."""

    return {
        f"{PKG}/CHANGELOG.d/_meta.md": "# Changelog\n",
        f"{PKG}/CHANGELOG.d/00010-a.md": "- a\n",
        f"{PKG}/CHANGELOG.d/00020-b.md": "- b\n",
        f"{DUP}/CHANGELOG.d/_meta.md": "# Changelog\n",
        f"{DUP}/CHANGELOG.d/00010-a.md": "- a\n",
        f"{DUP}/CHANGELOG.d/00010-b.md": "- b\n",
        f"{OLD}/CHANGELOG.md": "# Changelog\n",
        core.RANKS_BASELINE: baseline(f"{DUP}/CHANGELOG.d"),
        core.MONOLITHS_BASELINE: baseline(OLD),
        core.EMPTY_BASELINE: baseline(f"{DUP}/CHANGELOG.d/00020-empty.md"),
        f"{DUP}/CHANGELOG.d/00020-empty.md": "",
    }


class FakeRepo:
    """``core.Repo`` over dicts: path -> text, bytes or (mode, text)."""

    def __init__(self, index: dict, base: dict | None = None) -> None:
        self.trees = {None: index, "base": index if base is None else base}
        self.store: dict[str, bytes] = {}

    def entries(self, rev: str | None) -> list[core.Entry]:
        found = []
        for path, value in self.trees[rev].items():
            mode, stage = "100644", 0
            if isinstance(value, tuple):
                mode, value, *rest = value
                stage = rest[0] if rest else 0
            data = value.encode() if isinstance(value, str) else value
            oid = hashlib.sha1(
                b"blob " + str(len(data)).encode("ascii") + b"\0" + data
            ).hexdigest()
            self.store[oid] = data
            found.append(core.Entry(mode, oid, path, stage))
        return found

    def blobs(self, oids):
        return {oid: self.store[oid] for oid in oids}

    def merge_base(self, ref: str, rev: str | None) -> str:
        self.merge_base_rev = rev
        if ref != "main":
            raise core.PolicyError("cannot resolve")
        return "base"


def findings(tree: dict, base: dict | None = None) -> list[str]:
    ref = None if base is None else "main"
    return core.check(FakeRepo(tree, base), base_ref=ref).findings


class RuleTests(unittest.TestCase):
    def assert_one(self, found: list[str], *wanted: str) -> None:
        self.assertEqual(len(found), 1, found)
        for text in wanted:
            self.assertIn(text, found[0])

    def test_clean_tree_passes_and_is_counted(self) -> None:
        result = core.check(FakeRepo(clean_tree()), base_ref="main")
        self.assertEqual(result.findings, [])
        counts = (result.shard_dirs, result.repeated, result.monoliths)
        self.assertEqual(counts, (2, 1, 1))

    def test_missing_meta_fails(self) -> None:
        tree = clean_tree()
        del tree[f"{PKG}/CHANGELOG.d/_meta.md"]
        self.assert_one(findings(tree), "R1", PKG, "no _meta.md")

    def test_new_repeated_rank_fails_and_names_both_files(self) -> None:
        tree = clean_tree()
        tree[f"{PKG}/CHANGELOG.d/00020-c.md"] = "- c\n"
        self.assert_one(findings(tree), "R2", "00020-b.md, 00020-c.md")

    def test_unranked_and_non_markdown_files_never_collide(self) -> None:
        tree = clean_tree()
        for name in ("0.1.0.md", "0.2.0.md", "00010-journal.json"):
            tree[f"{PKG}/CHANGELOG.d/{name}"] = (
                b"\xff" if name.endswith("json") else "x"
            )
        self.assertEqual(findings(tree), [])

    def assert_stale(self, tree: dict, *wanted: str) -> None:
        result = core.check(FakeRepo(tree, clean_tree()), base_ref="main")
        self.assertEqual(result.findings, [])
        self.assert_one(result.warnings, "stale entry", "delete the line", *wanted)

    def test_stale_rank_entry_warns(self) -> None:
        tree = clean_tree()
        del tree[f"{DUP}/CHANGELOG.d/00010-b.md"]
        self.assert_stale(tree, "R2", f"`{DUP}/CHANGELOG.d`", core.RANKS_BASELINE)

    def test_new_empty_shard_fails(self) -> None:
        for name in ("00030-x.md", "_meta.md"):
            tree = clean_tree()
            tree[f"{PKG}/CHANGELOG.d/{name}"] = ""
            self.assert_one(findings(tree), "R4", name, "empty shard")

    def test_stale_empty_shard_entry_warns(self) -> None:
        tree = clean_tree()
        tree[f"{DUP}/CHANGELOG.d/00020-empty.md"] = "- written\n"
        self.assert_stale(tree, "R4", "00020-empty.md", core.EMPTY_BASELINE)

    def test_new_monolith_fails(self) -> None:
        for root in ("packages", "programs"):
            tree = clean_tree()
            tree[f"code/{root}/rust/new/CHANGELOG.md"] = "# Changelog\n"
            self.assert_one(findings(tree), "R3", "rust/new", "start sharded")

    def test_monolith_outside_packages_and_programs_is_ignored(self) -> None:
        tree = clean_tree()
        tree["code/learning/x/CHANGELOG.md"] = "x"
        tree["docs/CHANGELOG.md"] = "x"
        self.assertEqual(findings(tree), [])

    def test_stale_monolith_entry_warns_after_sharding_or_removal(self) -> None:
        sharded = clean_tree()
        sharded[f"{OLD}/CHANGELOG.d/_meta.md"] = "# Changelog\n"
        removed = clean_tree()
        del removed[f"{OLD}/CHANGELOG.md"]
        result = core.check(FakeRepo(sharded, clean_tree()), base_ref="main")
        self.assertEqual(len(result.findings), 1, result.findings)
        self.assertIn("R6", result.findings[0])
        self.assert_one(result.warnings, "R3", f"`{OLD}`", core.MONOLITHS_BASELINE)
        self.assert_stale(removed, "R3", f"`{OLD}`", core.MONOLITHS_BASELINE)

    def test_growth_against_the_base_fails_even_when_the_tree_agrees(self) -> None:
        tree = clean_tree()
        tree[f"{PKG}/CHANGELOG.d/00020-c.md"] = "- c\n"
        tree["code/packages/go/new/CHANGELOG.md"] = "x"
        tree[core.RANKS_BASELINE] = baseline(f"{DUP}/CHANGELOG.d", f"{PKG}/CHANGELOG.d")
        tree[core.MONOLITHS_BASELINE] = baseline("code/packages/go/new", OLD)
        found = findings(tree, base=clean_tree())
        self.assertEqual(len(found), 2, found)
        self.assertTrue(all(x.startswith("R5") for x in found), found)

    def test_shrinking_against_the_base_passes(self) -> None:
        tree = clean_tree()
        del tree[f"{OLD}/CHANGELOG.md"]
        tree[core.MONOLITHS_BASELINE] = baseline()
        self.assertEqual(findings(tree, base=clean_tree()), [])

    def test_base_without_baselines_is_reported_not_failed(self) -> None:
        result = core.check(FakeRepo(clean_tree(), {}), base_ref="main")
        self.assertEqual(result.findings, [])
        self.assertEqual(len(result.notes), 3)

    def test_parse_failures(self) -> None:
        cases = {
            "not valid UTF-8": b"### Added \x97\n",
            "NUL byte": b"a\0b",
            "conflict marker": "a\n<<<<<<< ours\nb\n",
        }
        for wanted, data in cases.items():
            tree = clean_tree()
            tree[f"{PKG}/CHANGELOG.d/00030-x.md"] = data
            self.assert_one(findings(tree), "R1", "00030-x.md", wanted)

    def test_setext_underline_is_not_a_conflict_marker(self) -> None:
        self.assertIsNone(core.content_finding("p", b"Title\n=======\n"))

    def test_shape_failures(self) -> None:
        cases = [
            ("00030-x.md", (LINK, "../x"), "not a regular file"),
            ("sub/00030-x.md", "x", "nested"),
            ("00030-x.md", ("100644", "x", 2), "unresolved merge"),
        ]
        for name, value, wanted in cases:
            tree = clean_tree()
            tree[f"{PKG}/CHANGELOG.d/{name}"] = value
            self.assert_one(findings(tree), "R1", wanted)

    def test_a_link_named_changelog_d_fails(self) -> None:
        tree = clean_tree()
        tree["code/packages/go/l/CHANGELOG.d"] = (LINK, "../foo/CHANGELOG.d")
        self.assert_one(findings(tree), "R1", "must be a directory")


class DualFormatTests(unittest.TestCase):
    """R6 compares exact Git identity, with no mutable exception list."""

    @staticmethod
    def inherited() -> dict:
        tree = clean_tree()
        for package in (
            "code/packages/go/bitset", "code/packages/go/graph",
            "code/packages/ocaml/historical-web", "code/packages/rust/hw-proof",
        ):
            tree[f"{package}/CHANGELOG.md"] = "# Original\n"
            tree[f"{package}/CHANGELOG.d/_meta.md"] = "# Shards\n"
        return tree

    def test_all_four_inherited_appends_fail(self) -> None:
        base = self.inherited()
        for package in (
            "code/packages/go/bitset", "code/packages/go/graph",
            "code/packages/ocaml/historical-web", "code/packages/rust/hw-proof",
        ):
            changed = dict(base)
            changed[f"{package}/CHANGELOG.md"] += "- appended\n"
            result = core.check(FakeRepo(changed, base), base_ref="main")
            self.assertEqual(len(result.findings), 1, (package, result.findings))
            self.assertIn(f"R6 {package}", result.findings[0])

    def test_new_dual_or_case_only_rename_fails(self) -> None:
        base = self.inherited()
        new = dict(base)
        new["code/packages/go/fresh/CHANGELOG.md"] = "# New\n"
        new["code/packages/go/fresh/CHANGELOG.d/_meta.md"] = "# Shards\n"
        result = core.check(FakeRepo(new, base), base_ref="main")
        self.assertEqual(len(result.findings), 1, result.findings)
        self.assertIn("new dual-format", result.findings[0])

        renamed = dict(base)
        value = renamed.pop("code/packages/go/graph/CHANGELOG.md")
        renamed["code/packages/go/graph/changelog.md"] = value
        result = core.check(FakeRepo(renamed, base), base_ref="main")
        self.assertEqual(len(result.findings), 1, result.findings)
        self.assertIn("changed path, mode, or blob", result.findings[0])

    def test_mode_change_and_duplicate_case_fail(self) -> None:
        base = self.inherited()
        changed = dict(base)
        changed["code/packages/go/graph/CHANGELOG.md"] = (LINK, "target")
        result = core.check(FakeRepo(changed, base), base_ref="main")
        self.assertEqual(len(result.findings), 1, result.findings)
        self.assertIn("merged regular file", result.findings[0])

        duplicate = dict(base)
        duplicate["code/packages/go/graph/changelog.md"] = "# Duplicate\n"
        result = core.check(FakeRepo(duplicate, base), base_ref="main")
        self.assertEqual(len(result.findings), 1, result.findings)
        self.assertIn("one merged regular file", result.findings[0])

    def test_shard_removal_returns_to_r3_and_shard_only_passes(self) -> None:
        base = self.inherited()
        no_shards = {p: v for p, v in base.items()
                     if not p.startswith("code/packages/go/graph/CHANGELOG.d/")}
        result = findings(no_shards, base)
        self.assertEqual(len(result), 1, result)
        self.assertIn("R3 code/packages/go/graph", result[0])
        no_monolith = dict(base)
        del no_monolith["code/packages/go/graph/CHANGELOG.md"]
        self.assertEqual(findings(no_monolith, base), [])

    def test_no_base_reports_each_dual_without_claiming_protection(self) -> None:
        result = core.check(FakeRepo(self.inherited()))
        self.assertEqual(result.findings, [])
        self.assertEqual(len([n for n in result.notes if n.startswith("R6 ")]), 4)


class FailClosedTests(unittest.TestCase):
    def assert_refused(self, tree: dict, wanted: str, **kwargs) -> None:
        with self.assertRaisesRegex(core.PolicyError, wanted):
            core.check(FakeRepo(tree, kwargs.pop("base", None)), **kwargs)

    def test_empty_listing(self) -> None:
        self.assert_refused({}, "refusing to pass")

    def test_missing_baseline(self) -> None:
        tree = clean_tree()
        del tree[core.MONOLITHS_BASELINE]
        self.assert_refused(tree, "is missing")

    def test_unsorted_duplicate_undecodable_or_linked_baseline(self) -> None:
        for value, wanted in [
            (baseline("b", "a"), "sorted and unique"),
            (baseline("a", "a"), "sorted and unique"),
            (b"\xff", "not valid UTF-8"),
            ((LINK, "x"), "regular"),
        ]:
            tree = clean_tree()
            tree[core.RANKS_BASELINE] = value
            self.assert_refused(tree, wanted)

    def test_unresolvable_base_ref(self) -> None:
        self.assert_refused(clean_tree(), "cannot resolve", base_ref="nope")


class PruneTests(unittest.TestCase):
    def test_removes_stale_lines_only_and_never_adds(self) -> None:
        tree = clean_tree()
        del tree[f"{OLD}/CHANGELOG.md"]
        tree["code/packages/go/new/CHANGELOG.md"] = "x"  # new: stays unlisted
        pruned = core.pruned_baselines(FakeRepo(tree))
        self.assertEqual(list(pruned), [core.MONOLITHS_BASELINE])
        self.assertEqual(
            core.parse_baseline(pruned[core.MONOLITHS_BASELINE].encode(), "p"), set()
        )
        tree.update(pruned)
        result = core.check(FakeRepo(tree))
        self.assertEqual(result.warnings, [])
        self.assertEqual(len(result.findings), 1, result.findings)

    def test_nothing_to_prune(self) -> None:
        self.assertEqual(core.pruned_baselines(FakeRepo(clean_tree())), {})


class WriteTests(unittest.TestCase):
    def test_current_baselines_describe_the_tree(self) -> None:
        tree = clean_tree()
        written = core.current_baselines(FakeRepo(tree))
        tree.update(written)
        self.assertEqual(findings(tree), [])
        self.assertTrue(written[core.MONOLITHS_BASELINE].endswith(f"{OLD}\n"))


class MainTests(unittest.TestCase):
    def run_main(self, argv: list[str], tree: dict, base: dict | None = None):
        out: list[str] = []
        err: list[str] = []
        written: dict[Path, str] = {}
        code = policy.main(
            argv,
            repo=FakeRepo(tree, base),
            write=lambda root, path, text: written.__setitem__(root / path, text),
            info=out.append,
            problem=err.append,
        )
        return code, out, err, written

    def test_exit_statuses(self) -> None:
        code, out, err, _ = self.run_main(["check"], clean_tree())
        self.assertEqual((code, err), (0, []))
        self.assertIn("no new violations. 2 CHANGELOG.d", out[0])

        tree = clean_tree()
        del tree[f"{PKG}/CHANGELOG.d/_meta.md"]
        code, _, err, _ = self.run_main(["check"], tree)
        self.assertEqual(code, 1)
        self.assertIn("1 finding(s)", err[-1])

        code, _, err, _ = self.run_main(["check"], {})
        self.assertEqual(code, 2)
        self.assertIn("refusing", err[0])

    def test_notes_are_printed(self) -> None:
        code, out, _, _ = self.run_main(
            ["check", "--base-ref", "main"], clean_tree(), {}
        )
        self.assertEqual(code, 0)
        self.assertIn("growth not checked", out[0])

    def test_write_writes_exactly_the_three_baselines(self) -> None:
        code, _, _, written = self.run_main(["write", "--root", "/r"], clean_tree())
        self.assertEqual(code, 0)
        self.assertEqual(set(written), {Path("/r") / p for p in core.BASELINES})

    def test_stale_entry_prints_a_warning_and_exits_0(self) -> None:
        tree = clean_tree()
        del tree[f"{OLD}/CHANGELOG.md"]
        code, out, err, _ = self.run_main(["check"], tree)
        self.assertEqual((code, err), (0, []))
        self.assertIn("WARNING: R3 stale entry", out[0])
        self.assertIn(f"delete the line `{OLD}`", out[0])

    def test_prune(self) -> None:
        tree = clean_tree()
        del tree[f"{OLD}/CHANGELOG.md"]
        code, _, _, written = self.run_main(["prune", "--root", "/r"], tree)
        self.assertEqual(code, 0)
        self.assertEqual(list(written), [Path("/r") / core.MONOLITHS_BASELINE])

        code, out, _, written = self.run_main(["prune"], clean_tree())
        self.assertEqual((code, written), (0, {}))
        self.assertIn("no stale entries", out[0])


class GitAdapterTests(unittest.TestCase):
    """The adapter against canned git output."""

    def repo(self, replies: dict[str, bytes]) -> policy.GitRepo:
        self.calls: list[list[str]] = []

        def run(args, stdin):
            self.calls.append(list(args))
            return replies[args[0]]

        return policy.GitRepo(run)

    def test_entries_from_the_index_and_from_a_commit(self) -> None:
        repo = self.repo({"ls-files": b"100644 aa 2\tcode/a b\0"})
        self.assertEqual(
            repo.entries(None), [core.Entry("100644", "aa", "code/a b", 2)]
        )
        repo = self.repo({"rev-parse": b"c0\n", "ls-tree": b"100644 blob aa\tcode/x\0"})
        self.assertEqual(repo.entries("HEAD"), [core.Entry("100644", "aa", "code/x")])
        self.assertIn("c0", self.calls[1])

    def test_blobs_are_split_by_size(self) -> None:
        repo = self.repo({"cat-file": b"aa blob 3\na\nb\nbb blob 0\n\n"})
        self.assertEqual(repo.blobs(["aa", "bb"]), {"aa": b"a\nb", "bb": b""})
        self.assertEqual(repo.blobs([]), {})

    def test_missing_blob_is_refused(self) -> None:
        repo = self.repo({"cat-file": b"aa missing\n"})
        with self.assertRaisesRegex(core.PolicyError, "cannot be read"):
            repo.blobs(["aa"])

    def test_merge_base_and_option_like_refs(self) -> None:
        repo = self.repo({"rev-parse": b"c0\n", "merge-base": b"b0\n"})
        self.assertEqual(repo.merge_base("origin/main", None), "b0")
        for ref in ("", "--upload-pack=x"):
            with self.assertRaisesRegex(core.PolicyError, "invalid ref"):
                repo.merge_base(ref, None)

    def test_merge_base_uses_the_checked_rev(self) -> None:
        for rev, head in ((None, "HEAD^{commit}"), ("topic", "topic^{commit}")):
            repo = self.repo({"rev-parse": b"c0\n", "merge-base": b"b0\n"})
            repo.merge_base("main", rev)
            self.assertEqual(self.calls[0], ["rev-parse", "--verify", head])


class HardeningTests(unittest.TestCase):
    def test_monolith_in_any_letter_case(self) -> None:
        for name in ("changelog.md", "ChangeLog.MD"):
            tree = clean_tree()
            tree[f"code/packages/go/case/{name}"] = "x"
            self.assertEqual(len(findings(tree)), 1, name)
        tree = clean_tree()
        tree["code/packages/go/case/changelog.md.txt"] = "x"
        self.assertEqual(findings(tree), [])

    def test_case_variant_of_meta_is_a_missing_meta(self) -> None:
        tree = clean_tree()
        tree[f"{PKG}/CHANGELOG.d/_META.md"] = tree.pop(f"{PKG}/CHANGELOG.d/_meta.md")
        found = findings(tree)
        self.assertEqual(len(found), 1, found)
        self.assertIn("no _meta.md", found[0])

    def test_bad_shard_names(self) -> None:
        for name, wanted in [
            ("00030-a\nb.md", "control character"),
            ("00030-a\r.md", "control character"),
            ("a\x7f.json", "control character"),
            ("00030-a.MD", "lowercase .md"),
            ("00030-a.Md", "lowercase .md"),
        ]:
            tree = clean_tree()
            tree[f"{PKG}/CHANGELOG.d/{name}"] = "x"
            found = findings(tree)
            self.assertEqual(len(found), 1, (name, found))
            self.assertIn(wanted, found[0])
        tree = clean_tree()
        tree[f"{PKG}/CHANGELOG.d/00030-fine name.md"] = "x"
        self.assertEqual(findings(tree), [])

    def test_rank_needs_a_full_match(self) -> None:
        self.assertEqual(core.repeated_ranks(["00010-a.md", "00010-b.md\n"]), {})
        self.assertIn("00010", core.repeated_ranks(["00010-a.md", "00010-b.md"]))

    def test_checked_rev_reaches_the_merge_base(self) -> None:
        repo = FakeRepo(clean_tree())
        repo.trees["topic"] = repo.trees[None]
        core.check(repo, rev="topic", base_ref="main")
        self.assertEqual(repo.merge_base_rev, "topic")
        core.check(repo, base_ref="main")
        self.assertIsNone(repo.merge_base_rev)

    def test_baseline_refuses_unlistable_paths(self) -> None:
        for bad in ("code/a\nb", "code/a\rb", "code/a\u2028b", "code/a\udcff"):
            with self.assertRaisesRegex(core.PolicyError, "rename it"):
                core.format_baseline(core.MONOLITHS_BASELINE, [bad])
        self.assertIn(
            "code/a b\n",
            core.format_baseline(core.MONOLITHS_BASELINE, ["code/a b"]),
        )

    def test_printed_lines_hold_no_raw_control_characters(self) -> None:
        tree = clean_tree()
        tree["code/packages/go/x\n::error::y/CHANGELOG.md"] = "x"
        err: list[str] = []
        policy.main(["check"], repo=FakeRepo(tree), problem=err.append)
        self.assertIn("x\\n::error::y", err[0])
        self.assertFalse(any("\n" in line for line in err))
        self.assertEqual(core.printable("a b/é"), "a b/é")


class WriterTests(unittest.TestCase):
    """``write_text`` against a real temporary directory."""

    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "repo"
        self.outside = Path(tmp.name) / "outside"
        self.root.mkdir()
        self.outside.mkdir()

    def test_writes_a_plain_path(self) -> None:
        policy.write_text(self.root, "code/a/b.txt", "x\n")
        self.assertEqual((self.root / "code/a/b.txt").read_text(), "x\n")

    def test_refuses_a_linked_target_or_parent(self) -> None:
        (self.root / "linked").symlink_to(self.outside, target_is_directory=True)
        (self.root / "file").symlink_to(self.outside / "f")
        for relative in ("linked/b.txt", "file"):
            with self.assertRaisesRegex(core.PolicyError, "through the link"):
                policy.write_text(self.root, relative, "x")
        self.assertEqual(list(self.outside.iterdir()), [])

    def test_refuses_to_leave_the_root(self) -> None:
        with self.assertRaisesRegex(core.PolicyError, "outside the repository"):
            policy.write_text(self.root, "../outside/b.txt", "x")
        self.assertEqual(list(self.outside.iterdir()), [])


if __name__ == "__main__":
    unittest.main()
