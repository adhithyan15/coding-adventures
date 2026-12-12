from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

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


if __name__ == "__main__":
    unittest.main()
