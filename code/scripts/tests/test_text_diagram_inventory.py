from __future__ import annotations

import json
import os
import stat
import subprocess
import sys
import tempfile
import unittest
from types import SimpleNamespace
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import text_diagram_inventory as inventory


class TextDiagramInventoryTests(unittest.TestCase):
    def make_repo(self, files: dict[str, str]) -> Path:
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        subprocess.run(["git", "init", "-q", str(root)], check=True)
        for name, content in files.items():
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content, encoding="utf-8")
        subprocess.run(["git", "-C", str(root), "add", "--all"], check=True)
        return root

    def test_inventories_mermaid_and_source_comment_drawings(self) -> None:
        root = self.make_repo(
            {
                "guide.md": "```mermaid\nflowchart LR\n A --> B\n```\n",
                "sample.rs": "// ┌────┐     ┌────┐\n// │ AST│ ──> │ IR │\n// └────┘     └────┘\n",
            }
        )
        report = inventory.build_inventory(root)
        self.assertEqual(report["candidateCount"], 2)
        self.assertEqual(report["candidateKinds"], {"mermaid": 1, "unicode": 1})
        self.assertEqual(report["reviewCounts"], {"needs_review": 2})
        self.assertEqual({candidate["context"] for candidate in report["candidates"]}, {"markdown_fence", "source_comment"})

    def test_tables_and_terminal_transcripts_are_explicit_exclusions(self) -> None:
        root = self.make_repo(
            {
                "guide.md": "| Name | Value |\n| --- | --- |\n| A | B |\n\n$ echo A\n$ echo B\n",
                "shell.sh": "# $ echo A\n# $ echo B\n",
            }
        )
        report = inventory.build_inventory(root)
        self.assertEqual(report["candidateCount"], 0)
        self.assertGreater(report["excludedBlocks"].get("markdown_table", 0), 0)
        self.assertGreater(report["excludedBlocks"].get("terminal_transcript", 0), 0)

    def test_ascii_box_flow_is_inventoried_but_hyphenated_prose_is_not(self) -> None:
        root = self.make_repo(
            {
                "guide.md": "The release uses a parser--layout--paint pipeline with narrow interfaces.\n\n"
                "```text\n+------+     +------+\n| AST  | --> | IR   |\n+------+     +------+\n```\n"
            }
        )
        report = inventory.build_inventory(root)
        self.assertEqual(report["candidateCount"], 1)
        self.assertEqual(report["candidateKinds"], {"ascii": 1})

    def test_review_manifest_is_bound_to_file_and_source_digest(self) -> None:
        root = self.make_repo({"guide.md": "```mermaid\nflowchart LR\n A --> B\n```\n"})
        candidate = inventory.scan_markdown("guide.md", (root / "guide.md").read_text())[0][0]
        reviews = root / "review.json"
        reviews.write_text(json.dumps({"converted": [{"path": "guide.md", "sourceSha256": candidate["sourceSha256"]}], "excluded": []}))
        report = inventory.build_inventory(root, reviews)
        self.assertEqual(report["reviewCounts"], {"converted": 1})
        reviews.write_text(json.dumps({"converted": [{"path": "other.md", "sourceSha256": candidate["sourceSha256"]}], "excluded": []}))
        report = inventory.build_inventory(root, reviews)
        self.assertEqual(report["reviewCounts"], {"needs_review": 1})

    def test_existing_rendered_occurrence_can_be_marked_upgraded_without_claiming_conversion(self) -> None:
        root = self.make_repo({"guide.md": "```mermaid\nflowchart LR\n A --> B\n```\n"})
        candidate = inventory.scan_markdown("guide.md", (root / "guide.md").read_text())[0][0]
        reviews = root / "review.json"
        reviews.write_text(json.dumps({"upgradedExisting": [{"path": "guide.md", "sourceSha256": candidate["sourceSha256"]}]}))
        report = inventory.build_inventory(root, reviews)
        self.assertEqual(report["reviewCounts"], {"upgraded_existing_renderer": 1})

    def test_oversized_regular_file_is_reported_without_scanning(self) -> None:
        root = self.make_repo({"large.md": "x" * (inventory.MAX_FILE_BYTES + 1)})
        report = inventory.build_inventory(root)
        self.assertEqual(report["candidateCount"], 0)
        self.assertEqual(report["skippedFiles"].get("over_limit"), 1)

    def test_external_symlink_target_is_not_followed(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            root = base / "repo"
            root.mkdir()
            outside = base / "outside.md"
            outside.write_text("```mermaid\nflowchart LR\n A --> B\n```\n", encoding="utf-8")
            (root / "linked.md").symlink_to(outside)
            subprocess.run(["git", "-C", str(root), "init", "-q"], check=True)
            subprocess.run(["git", "-C", str(root), "add", "--all"], check=True)

            report = inventory.build_inventory(root)

        self.assertEqual(report["candidateCount"], 0)
        self.assertEqual(report["skippedFiles"].get("symlink"), 1)

    def test_invalid_utf8_tracked_path_is_skipped_and_serializable(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "-C", str(root), "init", "-q"], check=True)
            invalid_name = os.fsdecode(b"bad-\xff.md")
            (root / invalid_name).write_text("```mermaid\nflowchart LR\n A --> B\n```\n", encoding="utf-8")
            subprocess.run(["git", "-C", str(root), "add", "--all"], check=True)

            report = inventory.build_inventory(root)

        self.assertFalse(report["coverageComplete"])
        self.assertEqual(report["skippedFiles"].get("non_utf8_path"), 1)
        self.assertEqual(report["candidateCount"], 0)
        json.dumps(report, ensure_ascii=False).encode("utf-8")

    def test_symlink_directory_component_is_not_followed(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            root = base / "repo"
            outside = base / "outside"
            root.mkdir()
            outside.mkdir()
            (outside / "diagram.md").write_text("```mermaid\nflowchart LR\n A --> B\n```\n", encoding="utf-8")
            (root / "linked-dir").symlink_to(outside, target_is_directory=True)
            root_fd = os.open(root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
            try:
                payload, reason, consumed = inventory.read_tracked_file(root_fd, "linked-dir/diagram.md")
            finally:
                os.close(root_fd)
        self.assertIsNone(payload)
        self.assertEqual(reason, "symlink")
        self.assertEqual(consumed, 0)

    def test_nonregular_file_is_rejected_before_open(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            os.mkfifo(root / "stream.md")
            root_fd = os.open(root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
            try:
                payload, reason, consumed = inventory.read_tracked_file(root_fd, "stream.md")
            finally:
                os.close(root_fd)
        self.assertIsNone(payload)
        self.assertEqual(reason, "non_regular")
        self.assertEqual(consumed, 0)

    def test_read_cap_still_holds_if_file_grows_after_initial_stat(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            target = root / "growing.md"
            target.write_bytes(b"x" * (inventory.MAX_FILE_BYTES + 100))
            root_fd = os.open(root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
            original_stat = os.stat
            original_fstat = os.fstat
            original_read = os.read
            reads: list[int] = []

            def understated(metadata: os.stat_result) -> SimpleNamespace:
                return SimpleNamespace(st_mode=metadata.st_mode, st_dev=metadata.st_dev, st_ino=metadata.st_ino, st_size=0)

            def fake_stat(path, *args, **kwargs):
                metadata = original_stat(path, *args, **kwargs)
                return understated(metadata) if path == "growing.md" else metadata

            def fake_fstat(fd):
                return understated(original_fstat(fd))

            def tracked_read(fd, size):
                reads.append(size)
                return original_read(fd, size)

            try:
                with patch.object(inventory.os, "stat", side_effect=fake_stat), patch.object(
                    inventory.os, "fstat", side_effect=fake_fstat
                ), patch.object(inventory.os, "read", side_effect=tracked_read):
                    payload, reason, consumed = inventory.read_tracked_file(root_fd, "growing.md")
            finally:
                os.close(root_fd)

        self.assertIsNone(payload)
        self.assertEqual(reason, "over_limit")
        self.assertEqual(consumed, inventory.MAX_FILE_BYTES + 1)
        self.assertEqual(sum(reads), inventory.MAX_FILE_BYTES + 1)

    def test_inventory_bytes_are_deterministic(self) -> None:
        root = self.make_repo({"guide.md": "```mermaid\nflowchart LR\n A --> B\n```\n"})
        first = json.dumps(inventory.build_inventory(root), ensure_ascii=False, sort_keys=True)
        second = json.dumps(inventory.build_inventory(root), ensure_ascii=False, sort_keys=True)
        self.assertEqual(first, second)

    def test_path_enumeration_budget_marks_incomplete_coverage(self) -> None:
        root = self.make_repo({"a.md": "A\n", "b.md": "B\n"})
        with patch.object(inventory, "MAX_TRACKED_PATHS", 1):
            report = inventory.build_inventory(root)
        self.assertFalse(report["coverageComplete"])
        self.assertEqual(report["skippedFiles"].get("tracked_path_count_budget"), 1)

    def test_path_output_byte_budget_marks_incomplete_coverage(self) -> None:
        root = self.make_repo({"a.md": "A\n"})
        with patch.object(inventory, "MAX_TRACKED_PATH_BYTES", 1):
            report = inventory.build_inventory(root)
        self.assertFalse(report["coverageComplete"])
        self.assertEqual(report["skippedFiles"].get("tracked_path_byte_budget"), 1)

    def test_platform_without_safe_descriptor_open_is_explicitly_incomplete(self) -> None:
        root = self.make_repo({"guide.md": "```mermaid\nflowchart LR\n A --> B\n```\n"})
        with patch.object(inventory, "SAFE_DESCRIPTOR_OPEN", False):
            report = inventory.build_inventory(root)
        self.assertFalse(report["coverageComplete"])
        self.assertEqual(report["skippedFiles"].get("safe_open_unsupported"), 1)
        self.assertEqual(report["candidateCount"], 0)

    def test_aggregate_read_budget_marks_incomplete_coverage(self) -> None:
        root = self.make_repo({"a.md": "A\n", "b.md": "B\n"})
        with patch.object(inventory, "MAX_TOTAL_READ_BYTES", 3):
            report = inventory.build_inventory(root)
        self.assertFalse(report["coverageComplete"])
        self.assertEqual(report["bytesRead"], 2)
        self.assertEqual(report["skippedFiles"].get("total_read_budget"), 1)

    def test_candidate_budget_marks_incomplete_coverage(self) -> None:
        root = self.make_repo({"guide.md": "```mermaid\nflowchart LR\n A --> B\n```\n\n```mermaid\nflowchart LR\n B --> C\n```\n"})
        with patch.object(inventory, "MAX_CANDIDATES", 1):
            report = inventory.build_inventory(root)
        self.assertEqual(report["candidateCount"], 1)
        self.assertFalse(report["coverageComplete"])
        self.assertEqual(report["skippedFiles"].get("candidate_count_budget"), 1)


if __name__ == "__main__":
    unittest.main()
