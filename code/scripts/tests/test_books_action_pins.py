"""Mutate in-memory workflow copies; never change the live checkout in tests."""

import copy
import json
import runpy
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
MODULE = ROOT / "code/scripts/check_books_action_pins.py"
PINS = ROOT / "code/scripts/config/books-action-pins.json"
WORKFLOW = ROOT / ".github/workflows/human-languages-books.yml"
check = runpy.run_path(str(MODULE))["check_workflow"]


class BooksActionPins(unittest.TestCase):
    def setUp(self):
        self.text = WORKFLOW.read_text()
        self.document = json.loads(PINS.read_text())
        self.pin = self.document["actions"][0]
        self.reference = self.pin["action"] + "@" + self.pin["sha"]

    def test_live_workflow_has_every_reviewed_immutable_identity(self):
        found = check(self.text, self.document)
        self.assertEqual(sum(found.values()), 15)
        self.assertEqual(len(found), 9)

    def test_mutable_short_changed_dynamic_and_unknown_actions_fail(self):
        for replacement in (
            "actions/checkout@v7",
            "actions/checkout@" + self.pin["sha"][:7],
            "actions/checkout@" + "f" * 40,
            "other/unreviewed@" + "f" * 40,
            "./local/action",
            "docker://alpine:latest",
            "${{ matrix.action }}",
        ):
            with self.subTest(replacement=replacement), self.assertRaises(ValueError):
                check(self.text.replace(self.reference, replacement, 1), self.document)

    def test_version_comment_is_part_of_the_offline_identity(self):
        changed = self.text.replace(
            self.reference + " # v7", self.reference + " # v99", 1
        )
        with self.assertRaisesRegex(ValueError, "unreviewed"):
            check(changed, self.document)

    def test_removed_all_or_single_actions_cannot_pass_vacuously(self):
        lines = self.text.splitlines()
        all_removed = "\n".join(
            line for line in lines if not line.lstrip().startswith("uses:")
        )
        single_removed = self.text.replace(
            "uses: " + self.reference + " # v7", "name: no action", 1
        )
        for changed in ("", all_removed, single_removed):
            with self.assertRaisesRegex(ValueError, "inventory mismatch"):
                check(changed, self.document)

    def test_extra_known_or_unknown_action_is_rejected(self):
        for action in (
            self.reference + " # v7",
            "other/unreviewed@" + "f" * 40 + " # v1",
        ):
            with self.assertRaises(ValueError):
                check(self.text + "\n      - uses: " + action, self.document)

    def test_comments_and_shell_block_scalars_are_not_actions(self):
        data = """
# uses: unreviewed/comment@v1
  fixture:
    runs-on: ubuntu-latest
    steps:
      - run: |
          uses: unreviewed/shell-text@v1
          echo "uses: is data here"

      - name: 'Ordinary quoted scalar'
        run: >-
          echo 'uses: more data'
"""
        self.assertEqual(sum(check(self.text + data, self.document).values()), 15)

    def test_multiline_step_name_cannot_hide_sibling_action(self):
        # A name may itself be a scalar body. Its real sibling `uses` starts
        # at the name key, not at the earlier sequence dash column.
        for header in (
            "|",
            ">",
            "|-",
            ">+",
            "|2",
            ">-2",
            "|2+",
            "| # uses: is comment data",
        ):
            for sequence_indent, dash_spaces in ((6, 1), (6, 3), (4, 1)):
                key_indent = sequence_indent + 1 + dash_spaces
                data = (
                    "\n  fixture:\n    runs-on: ubuntu-latest\n    steps:\n"
                    + " " * sequence_indent
                    + "-"
                    + " " * dash_spaces
                    + "name: "
                    + header
                    + "\n"
                    + " " * (key_indent + 2)
                    + "ordinary display name\n"
                    + " " * key_indent
                    + "uses: other/unreviewed@"
                    + "a" * 40
                    + " # v1\n"
                )
                with (
                    self.subTest(
                        header=header, indent=sequence_indent, spaces=dash_spaces
                    ),
                    self.assertRaisesRegex(ValueError, "unreviewed"),
                ):
                    check(self.text + data, self.document)

    def test_scalar_name_keeps_literal_uses_text_and_counts_approved_sibling(self):
        data = (
            "\n  fixture:\n    runs-on: ubuntu-latest\n    steps:\n"
            "      - name: |\n"
            "          uses: unreviewed/name-text@v1\n"
            "        uses: " + self.reference + " # v7\n"
        )
        document = copy.deepcopy(self.document)
        document["actions"][0]["occurrences"] += 1
        self.assertEqual(sum(check(self.text + data, document).values()), 16)

    def test_malformed_scalar_header_is_not_guessed(self):
        for header in ("|22", "|0", ">--", "|+2-", "| unsupported"):
            with (
                self.subTest(header=header),
                self.assertRaisesRegex(ValueError, "scalar"),
            ):
                check(
                    self.text + "\n  fixture:\n    name: " + header + "\n",
                    self.document,
                )

    def test_unsupported_yaml_forms_cannot_hide_an_action(self):
        for data in (
            '      - "uses": ' + self.reference + " # v7",
            '      - "us\\u0065s": ' + self.reference + " # v7",
            "      - {uses: " + self.reference + "}",
            "    steps: [{uses: " + self.reference + "}]",
            "      - uses: >\n          " + self.reference,
            "    steps: &shared\n      - uses: " + self.reference,
            "    steps: *shared",
            "    <<: *shared",
            "    ? uses",
            "\tuses: " + self.reference,
            "    other: {uses: " + self.reference + "}",
            "      uses:" + self.reference,
        ):
            with self.subTest(data=data), self.assertRaises(ValueError):
                check(self.text + "\n" + data, self.document)

    def test_missing_duplicate_or_malformed_pin_inventory_fails(self):
        documents = [[], {}, {"version": 1, "actions": []}]
        duplicate = copy.deepcopy(self.document)
        duplicate["actions"].append(duplicate["actions"][0])
        documents.append(duplicate)
        for key, value in (
            ("sha", "short"),
            ("action", "bad"),
            ("occurrences", 0),
            ("occurrences", True),
            ("runtime", "node16"),
            ("ref_url", "wrong"),
            ("annotated_tag_sha", "short"),
        ):
            changed = copy.deepcopy(self.document)
            changed["actions"][0][key] = value
            documents.append(changed)
        for document in documents:
            with (
                self.subTest(document=document),
                self.assertRaises((ValueError, KeyError, TypeError)),
            ):
                check(self.text, document)

    def test_tagged_encoded_mapping_keys_cannot_hide_an_extra_action(self):
        for key in (
            '!!str "us\\u0065s"',
            '!<tag:yaml.org,2002:str> "uses"',
            '! "uses"',
        ):
            changed = self.text + "\n      - " + key + ": other/action@v1\n"
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "tagged"):
                check(changed, self.document)

    def test_encoded_flow_jobs_and_key_case_cannot_hide_extra_actions(self):
        for data in (
            '  extra: {runs-on: ubuntu-latest, steps: [{"us\\u0065s": "other/action@v1"}]}',
            '  extra: !!map {runs-on: ubuntu-latest, steps: [{uses: "other/action@v1"}]}',
            "      - UsEs: other/action@v1",
            "  JoBs: {}",
        ):
            with self.subTest(data=data), self.assertRaises(ValueError):
                check(self.text + "\n" + data, self.document)

    def test_real_cli_succeeds_and_bad_fixture_fails_without_network(self):
        good = subprocess.run(
            ["python3", str(MODULE)], capture_output=True, text=True, check=False
        )
        self.assertEqual(good.returncode, 0, good.stderr)
        self.assertIn("15 invocations, 9", good.stdout)
        with tempfile.TemporaryDirectory() as root:
            fixture = Path(root) / "empty.yml"
            fixture.write_text("jobs: {}\n")
            bad = subprocess.run(
                ["python3", str(MODULE), "--workflow", str(fixture)],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(bad.returncode, 0)
            self.assertIn("Books action identity check failed", bad.stderr)


if __name__ == "__main__":
    unittest.main()
