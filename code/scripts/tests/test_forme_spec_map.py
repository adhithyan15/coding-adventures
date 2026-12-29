"""Durable contracts for the numbered Forme specification map."""

from __future__ import annotations

import json
import os
import re
import unittest
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[3]
SPECS = REPO_ROOT / "code" / "specs"
TYPESCRIPT_PACKAGES = REPO_ROOT / "code" / "packages" / "typescript"
TYPESCRIPT_PROGRAMS = REPO_ROOT / "code" / "programs" / "typescript"
TYPESCRIPT_SITES = REPO_ROOT / "code" / "sites"
FORME_STABLE_PACKAGE_VERSION = "1.0.0"
DOC00_PACKAGE_NAMES = {
    "forme-doc-code-block-decorator",
    "forme-doc-frontmatter",
    "forme-doc-heading-anchors",
    "forme-doc-page-shell",
    "forme-doc-search-client-js",
    "forme-doc-search-index-builder",
    "forme-doc-search-tokenizer",
    "forme-doc-sidebar-builder",
    "forme-doc-site-emitter",
    "forme-doc-syntax-highlighter",
    "forme-doc-toc-extractor",
}


def read_changelog(package_dir: Path) -> str:
    """Return a package's whole changelog, flat or sharded.

    A package keeps either one ``CHANGELOG.md`` or a sharded ``CHANGELOG.d/``
    directory: ``_meta.md`` holds the title and section headings, and each
    other ``*.md`` file holds one entry (a shard can also carry the version
    heading its entry sits under). Concatenating every shard in name order
    keeps all of that text, so a check such as "the 1.0.0 release heading is
    recorded" reads the same whichever layout the package uses. This mirrors
    ``changelog_mentions`` in ``code/scripts/release_gate.py``.
    """
    flat = package_dir / "CHANGELOG.md"
    if flat.is_file():
        return flat.read_text(encoding="utf-8")
    shard_dir = package_dir / "CHANGELOG.d"
    if not (shard_dir / "_meta.md").is_file():
        raise FileNotFoundError(
            f"{package_dir.name} has neither CHANGELOG.md nor CHANGELOG.d/_meta.md"
        )
    # End every shard on a line break before joining, so that a shard missing
    # its final newline cannot glue the next shard's heading onto its last
    # line (which would let "## 1.0.0 ...\n" match text that is not a heading).
    texts = (
        shard.read_text(encoding="utf-8") for shard in sorted(shard_dir.glob("*.md"))
    )
    return "".join(text if text.endswith("\n") else text + "\n" for text in texts)


NUMBERED_SPECS = {
    "FM01": "FM01-forme-kernel.md",
    "FM02": "FM02-forme-plugin-host.md",
    "FM03": "FM03-forme-orchestrator.md",
    "FM04": "FM04-forme-style-ir.md",
    "FM05": "FM05-forme-interactivity-ir.md",
    "FM06": "FM06-forme-aot-compiler.md",
    "FM07": "FM07-forme-cli-dev-server.md",
    "FM08": "FM08-forme-deploy-runner.md",
    "FM09": "FM09-forme-authoring-shell.md",
    "FM10": "FM10-forme-interactive-demos.md",
}

MARKDOWN_LINK = re.compile(r"\[[^\]]+\]\(([^)]+\.md(?:#[^)]+)?)\)")
ROADMAP_ROW = re.compile(
    r"^\| (?P<priority>\d+) \| (?P<id>FM-B\d{3}) \| "
    r"(?P<status>done|active|ready|blocked|later) \| "
    r"(?P<work>[^|]+) \| (?P<gate>[^|]+) \|$"
)

ROADMAP_HEADER = "| Priority | ID | Status | Work item | Acceptance gate |"
ROADMAP_SEPARATOR = "|---:|---|---|---|---|"


class FormeSpecMapTests(unittest.TestCase):
    def test_live_site_local_stages_target_kernel_api_v2(self) -> None:
        stage_sources: list[tuple[Path, str]] = []
        for directory, child_dirs, filenames in os.walk(TYPESCRIPT_SITES):
            child_dirs[:] = sorted(
                name
                for name in child_dirs
                if name not in {".forme", "dist", "node_modules"}
            )
            for filename in sorted(filenames):
                if not filename.endswith((".ts", ".tsx")):
                    continue
                path = Path(directory) / filename
                source = path.read_text(encoding="utf-8")
                if "defineStage(" in source:
                    stage_sources.append((path, source))

        self.assertTrue(stage_sources, "live Forme sites must expose stage definitions")
        for path, source in stage_sources:
            with self.subTest(stage=path.relative_to(TYPESCRIPT_SITES)):
                self.assertIn("KERNEL_API_VERSION", source)
                self.assertRegex(source, r"apiVersion:\s*KERNEL_API_VERSION")

    def test_forme_products_report_the_stable_version(self) -> None:
        for program_name in (
            "forme-doc-demo",
            "forme-hello-world",
            "forme-shell-desktop",
        ):
            with self.subTest(program=program_name):
                program_dir = TYPESCRIPT_PROGRAMS / program_name
                package = json.loads(
                    (program_dir / "package.json").read_text(encoding="utf-8")
                )
                lock = json.loads(
                    (program_dir / "package-lock.json").read_text(encoding="utf-8")
                )
                self.assertEqual(package["version"], FORME_STABLE_PACKAGE_VERSION)
                self.assertEqual(lock["version"], FORME_STABLE_PACKAGE_VERSION)
                self.assertEqual(
                    lock["packages"][""]["version"], FORME_STABLE_PACKAGE_VERSION
                )

        native_dir = TYPESCRIPT_PROGRAMS / "forme-shell-desktop" / "src-tauri"
        cargo_toml = (native_dir / "Cargo.toml").read_text(encoding="utf-8")
        cargo_lock = (native_dir / "Cargo.lock").read_text(encoding="utf-8")
        tauri_config = json.loads(
            (native_dir / "tauri.conf.json").read_text(encoding="utf-8")
        )
        self.assertRegex(
            cargo_toml,
            rf'(?m)^version = "{re.escape(FORME_STABLE_PACKAGE_VERSION)}"$',
        )
        self.assertRegex(
            cargo_lock,
            rf'(?s)name = "forme-shell-desktop-native"\nversion = "{re.escape(FORME_STABLE_PACKAGE_VERSION)}"',
        )
        self.assertEqual(tauri_config["version"], FORME_STABLE_PACKAGE_VERSION)

    def test_forme_packages_and_local_locks_share_the_stable_version(self) -> None:
        package_dirs = sorted(TYPESCRIPT_PACKAGES.glob("forme-*"))
        self.assertTrue(package_dirs, "Forme package set is empty")

        for package_dir in package_dirs:
            with self.subTest(package=package_dir.name):
                package = json.loads(
                    (package_dir / "package.json").read_text(encoding="utf-8")
                )
                self.assertTrue(package["name"].startswith("@coding-adventures/forme-"))
                self.assertEqual(package["version"], FORME_STABLE_PACKAGE_VERSION)

                lock = json.loads(
                    (package_dir / "package-lock.json").read_text(encoding="utf-8")
                )
                self.assertEqual(lock["version"], FORME_STABLE_PACKAGE_VERSION)
                self.assertEqual(
                    lock["packages"][""]["version"], FORME_STABLE_PACKAGE_VERSION
                )
                for entry_path, entry in lock["packages"].items():
                    name = entry.get("name", "")
                    if name.startswith("@coding-adventures/forme-"):
                        self.assertEqual(
                            entry.get("version"),
                            FORME_STABLE_PACKAGE_VERSION,
                            f"{package_dir.name}:{entry_path} carries {name} at a mixed version",
                        )

                changelog = read_changelog(package_dir)
                self.assertIn(
                    "## 1.0.0 — 2026-10-05\n",
                    changelog,
                    "stable package releases must be recorded in every changelog",
                )

    def test_live_site_locks_do_not_retain_pre_v1_forme_snapshots(self) -> None:
        for site_name in ("landing-page", "blog"):
            lock = json.loads(
                (TYPESCRIPT_SITES / site_name / "package-lock.json").read_text(
                    encoding="utf-8"
                )
            )
            for entry_path, entry in lock["packages"].items():
                name = entry.get("name", "")
                if name.startswith("@coding-adventures/forme-"):
                    with self.subTest(site=site_name, dependency=entry_path):
                        self.assertEqual(
                            entry.get("version"),
                            FORME_STABLE_PACKAGE_VERSION,
                            f"{site_name}:{entry_path} carries {name} at a mixed version",
                        )

    def test_kernel_api_v2_contract_and_migration_guide_are_pinned(self) -> None:
        kinds = (
            TYPESCRIPT_PACKAGES / "forme-types" / "src" / "kinds.ts"
        ).read_text(encoding="utf-8")
        self.assertRegex(kinds, r"KERNEL_API_VERSION = 2 as const")
        self.assertRegex(
            kinds,
            r'RenderedPage:\s+Object\.freeze\(\{ name: "RenderedPage",\s+version: "2\.0" \}\)',
        )

        migration = (
            TYPESCRIPT_PACKAGES / "forme-types" / "MIGRATION-v2.md"
        ).read_text(encoding="utf-8")
        self.assertIn("`RenderedPage.source` is removed", migration)
        self.assertIn("Hosts and runners reject v1", migration)

    def test_numbered_spec_map_is_complete_and_collision_free(self) -> None:
        actual = sorted(path.name for path in SPECS.glob("FM[0-9][0-9]-*.md"))
        expected = sorted(
            ["FM00-forme-completion-roadmap.md", "FM00-forme-vision.md"]
            + list(NUMBERED_SPECS.values())
        )
        self.assertEqual(actual, expected)

        for number, filename in NUMBERED_SPECS.items():
            with self.subTest(spec=number):
                first_line = (SPECS / filename).read_text(encoding="utf-8").splitlines()[0]
                self.assertTrue(
                    first_line.startswith(f"# {number} — "),
                    f"{filename} must own the {number} heading",
                )

    def test_every_forme_spec_has_an_implementation_status_ledger(self) -> None:
        for path in sorted(SPECS.glob("FM[0-9][0-9]-*.md")):
            with self.subTest(spec=path.name):
                text = path.read_text(encoding="utf-8")
                self.assertIn("## Implementation status\n", text)
                self.assertRegex(text, r"(?m)^\| (?:Surface|Area|Contract) \| Status \|")

    def test_completed_forme_surfaces_do_not_claim_deferred_delivery(self) -> None:
        stale_claims = {
            SPECS / "DOC00-docs-vision.md": (
                "**Status:** v0 vision document.  Per-package specs and\n> implementations follow.",
                "Two remaining decisions to confirm during implementation:",
                "**AOT (build-time) syntax highlighter.**  Themes are baked",
                "positions}]`.",
                "**Bloom filter per shard**",
                "**Forward index** for snippet generation",
                "Trigram side-index for fuzzy",
                "Score matching documents with BM25.",
                "Expandable/collapsible groups.",
                "Code block decoration + AOT syntax highlighting.",
                "`-2`, `-3`, etc. suffixes.",
            ),
            TYPESCRIPT_PACKAGES / "forme-doc-heading-anchors" / "src" / "slug.ts": (
                "the second one gets bumped to `-2`",
            ),
            SPECS / "FM01-forme-kernel.md": (
                "**Status:** Code-ready specification.",
                "| Interactivity shape | Placeholder active for compatibility |",
                "before a later kernel migration.",
            ),
            SPECS / "FM03-forme-orchestrator.md": (
                "**Status:** Code-ready specification.",
                "with FM02 layering in third-party plugins later.",
            ),
            SPECS / "FM04-forme-style-ir.md": (
                "**Status:** Code-ready specification.",
                "`forme-style-to-latex` (sketched; v0 ships only `-to-css`).",
                "| Live theme persistence/editor UX | Pending |",
                "### 9.3 The LaTeX translator (sketch)",
                "`forme-style-to-latex` (deferred to v0.2).",
                "sketched but not v0 deliverables",
                "forme-style-to-latex (v0.2)",
                "forme-style-to-terminal (v0.2)",
            ),
            SPECS / "FM06-forme-aot-compiler.md": (
                "**Status:** Implementation-reconciliation specification.",
                "remaining release gaps",
                "| Interactivity tree shaking | Active |",
            ),
            SPECS / "FM07-forme-cli-dev-server.md": (
                "authoring commands pending.",
                "| Authoring shell integration | In progress |",
            ),
            TYPESCRIPT_PACKAGES / "forme-manifest" / "README.md": (
                "v0.1.0 — implements FM02",
                "Not yet implemented (will land with `forme-plugin-host`):",
            ),
            TYPESCRIPT_PACKAGES / "forme-aot-page-bundle-emitter" / "README.md": (
                "Downstream (planned):",
            ),
            TYPESCRIPT_PACKAGES / "forme-doc-page-shell" / "README.md": (
                "Remaining DOC00 v0 packages:",
            ),
            TYPESCRIPT_PACKAGES / "forme-doc-search-index-builder" / "README.md": (
                "Remaining DOC00 v0 packages:",
            ),
            TYPESCRIPT_PACKAGES / "forme-load-assets-fs" / "README.md": (
                "capability-backed storage adapter is still pending",
            ),
            TYPESCRIPT_PACKAGES / "forme-resolve-asset-refs-fs" / "README.md": (
                "asset-aware emitter introduced later",
                "capability-backed storage adapter is still pending",
            ),
            TYPESCRIPT_PACKAGES / "forme-emit-fs" / "README.md": (
                "blog v0 effort",
                "Capability discipline (v0 pragmatic exception)",
                "v0 resolves it",
                "When FM02 lands",
                "## v0 simplifications (documented)",
                "FM05 interactivity usage\n  remains pending.",
            ),
            TYPESCRIPT_PACKAGES / "forme-emit-fs" / "src" / "index.ts": (
                "asset emission is a future stage",
                "v0 resolves it",
                "Read via `node:fs/promises`",
                "When FM02 lands",
                "v0 simplifications",
                "no asset stages yet",
                "renderer doesn't track them yet",
            ),
            TYPESCRIPT_PACKAGES / "forme-emit-fs" / "required_capabilities.json": (
                "Pragmatic v0 resolution",
                "read via node:fs/promises",
                "When FM02 lands",
            ),
            TYPESCRIPT_PACKAGES / "forme-emit-fs" / "tests" / "stage.test.ts": (
                "assets array is empty in v0",
            ),
            TYPESCRIPT_PACKAGES / "forme-types" / "README.md": (
                "stub style/interactivity",
            ),
            TYPESCRIPT_PACKAGES / "forme-types" / "src" / "index.ts": (
                "will replace.",
            ),
            TYPESCRIPT_PACKAGES / "forme-types" / "src" / "shapes.ts": (
                "will\n * tighten these",
                "FM04 will replace this",
                "FM05 will replace",
            ),
        }

        for path, claims in stale_claims.items():
            text = path.read_text(encoding="utf-8")
            for claim in claims:
                with self.subTest(path=path.relative_to(REPO_ROOT), claim=claim):
                    self.assertNotIn(claim, text)

    def test_doc00_v0_package_inventory_is_complete(self) -> None:
        actual = {
            path.parent.name
            for path in TYPESCRIPT_PACKAGES.glob("forme-doc-*/package.json")
        }
        self.assertEqual(actual, DOC00_PACKAGE_NAMES)

        vision = (SPECS / "DOC00-docs-vision.md").read_text(encoding="utf-8")
        for shipped_boundary in (
            "single deterministic `plain` span",
            "frequency with a configurable title-hit boost",
            "caller-injected shard fetcher",
            "CSS and browser UI wiring are caller-owned",
            "not a turnkey site generator",
        ):
            self.assertIn(shipped_boundary, vision)

        for readme in TYPESCRIPT_PACKAGES.glob("forme-doc-*/README.md"):
            text = readme.read_text(encoding="utf-8")
            with self.subTest(readme=readme.relative_to(REPO_ROOT)):
                self.assertNotIn("Next DOC00 v0 packages:", text)
                self.assertNotIn("Final DOC00 v0 package:", text)

    def test_roadmap_links_every_canonical_numbered_spec(self) -> None:
        roadmap = (SPECS / "FM00-forme-completion-roadmap.md").read_text(
            encoding="utf-8"
        )
        for number, filename in NUMBERED_SPECS.items():
            with self.subTest(spec=number):
                self.assertIn(f"[{number}]({filename})", roadmap)

    def test_roadmap_has_one_unique_active_item_until_completion(self) -> None:
        roadmap = (SPECS / "FM00-forme-completion-roadmap.md").read_text(
            encoding="utf-8"
        )
        backlog = roadmap.split("## Prioritized backlog\n", 1)[1].split(
            "## Dependency path\n", 1
        )[0]
        table_lines = [line for line in backlog.splitlines() if line.strip()]
        self.assertGreaterEqual(len(table_lines), 3, "roadmap backlog table is empty")
        self.assertEqual(table_lines[0], ROADMAP_HEADER)
        self.assertEqual(table_lines[1], ROADMAP_SEPARATOR)

        rows = []
        for line in table_lines[2:]:
            match = ROADMAP_ROW.fullmatch(line)
            self.assertIsNotNone(match, f"malformed roadmap backlog row: {line}")
            rows.append(match)

        self.assertTrue(rows, "roadmap must contain backlog rows")
        priorities = [int(row.group("priority")) for row in rows]
        identifiers = [row.group("id") for row in rows]
        active = [row.group("id") for row in rows if row.group("status") == "active"]
        unfinished = [
            row.group("id") for row in rows if row.group("status") != "done"
        ]
        self.assertEqual(
            priorities,
            list(range(len(rows))),
            "priorities must be ordered, unique, and contiguous from zero",
        )
        self.assertEqual(
            len(identifiers), len(set(identifiers)), "backlog IDs must be unique"
        )
        self.assertEqual(
            len(active),
            1 if unfinished else 0,
            "an unfinished roadmap must have exactly one active item; a completed roadmap must have none",
        )

    def test_release_quality_milestone_is_closed_and_audit_gaps_are_tracked(self) -> None:
        roadmap = (SPECS / "FM00-forme-completion-roadmap.md").read_text(
            encoding="utf-8"
        )
        self.assertIn(
            "| 69 | FM-B072 | done | Compose the supported-platform release gate |",
            roadmap,
        )
        self.assertIn(
            "| 70 | FM-B018 | done | Close release-quality gates |", roadmap
        )
        self.assertIn(
            "| 71 | FM-B029 | done | Make duplicate PR CI cancellation and merge state unambiguous |",
            roadmap,
        )
        self.assertIn("Authoring v1 is complete.", roadmap)
        self.assertIn(
            "| 72 | FM-B073 | done | Implement the declarative TOML pipeline form |",
            roadmap,
        )
        self.assertIn(
            "| 73 | FM-B074 | done | Enforce plugin extension-kind subtype compatibility |",
            roadmap,
        )
        self.assertIn(
            "| 74 | FM-B075 | done | Reconcile plugin-manifest kernel-kind recognition |",
            roadmap,
        )
        self.assertIn(
            "| 75 | FM-B076 | done | Reconcile shipped AOT and DOC00 completion surfaces |",
            roadmap,
        )

    def test_forme_spec_markdown_links_resolve(self) -> None:
        for path in sorted(SPECS.glob("FM[0-9][0-9]-*.md")):
            text = path.read_text(encoding="utf-8")
            for target in MARKDOWN_LINK.findall(text):
                file_target = target.split("#", 1)[0]
                if file_target.startswith(("http://", "https://")):
                    continue
                with self.subTest(spec=path.name, target=file_target):
                    self.assertTrue(
                        (path.parent / file_target).resolve().is_file(),
                        f"{path.name} links to missing {file_target}",
                    )


if __name__ == "__main__":
    unittest.main()
