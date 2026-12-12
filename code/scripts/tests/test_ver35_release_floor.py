"""Required capability qualification cannot be supplied by builder claims."""

from __future__ import annotations

import io
import json
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import release_gate as gate
from test_release_gate import _commit, _mini_repo, _tgz


class CapabilityFloorTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.repo, self.package = _mini_repo(self.root)
        self.pkg = self.repo / self.package
        # These are deliberately untrusted claims. Even when every old floor
        # passes, none is an independently qualified VER35 handoff.
        _commit(
            self.repo,
            {
                self.package + "/required_capabilities.json": json.dumps(
                    {"version": 1, "capabilities": []}
                ),
                self.package + "/effect_certificate.json": json.dumps(
                    {"label": "proved", "effects": []}
                ),
                self.package + "/ver35-qualification.json": json.dumps(
                    {"pass": True, "approved": True}
                ),
            },
        )
        with patch.object(gate.sys, "stdout", io.StringIO()):
            self.assertEqual(
                gate.main(
                    [
                        "--repo-root",
                        str(self.repo),
                        "assurance",
                        "--package",
                        self.package,
                    ]
                ),
                0,
            )
        _commit(
            self.repo,
            {self.package + "/ASSURANCE.md": (self.pkg / "ASSURANCE.md").read_text()},
        )
        self.out = self.root / "gate.json"
        self.lcov = self.root / "lcov.info"
        self.lcov.write_text(
            f"SF:{self.pkg}/src/lib.rs\nLF:100\nLH:95\nend_of_record\n"
        )
        self.prepare_artifact("coding_adventures_ct_compare")

    def prepare_artifact(self, name):
        self.artifact = self.root / f"{name}-0.1.0.crate"
        names = [
            "assurance_report.json",
            "ASSURANCE.md",
            "LICENSE",
            "src/lib.rs",
            "README.md",
            "CHANGELOG.md",
            "Cargo.toml",
            "required_capabilities.json",
            "effect_certificate.json",
            "ver35-qualification.json",
        ]
        members = {
            f"{name}-0.1.0/{file}": (self.pkg / file).read_bytes() for file in names
        }
        self.artifact.write_bytes(_tgz(members))
        required = gate.required_review_scope(
            self.repo,
            self.package,
            "rust",
            sorted(gate.artifact_members(self.artifact)),
        )
        record = {
            "schema": gate.REVIEW_SCHEMA,
            "outcome": "pass",
            "reviewer": "fixture",
            "date": "2026-12-11",
            "findings": [],
            "files": {path: gate.review_digest(self.repo, path) for path in required},
        }
        (self.pkg / "security-review.json").write_text(json.dumps(record))

    def arguments(self, *, dry=True, report_only=False):
        args = [
            "--repo-root",
            str(self.repo),
            "check",
            "--package",
            self.package,
            "--version",
            "0.1.0",
            "--out",
            str(self.out),
            "--signers-ref",
            "HEAD",
            "--artifact",
            str(self.artifact),
            "--lcov",
            str(self.lcov),
            "--tests-ran",
            "--lint-ran",
            "--report-check-ran",
            "--evidence-reproduced",
            "--jail-live",
            "--registry-has-version",
            "no",
            "--trusted-publishing",
        ]
        if dry:
            args.append("--dry-run")
        else:
            args.extend(["--tag", "rust/ct-compare/v0.1.0", "--commit", "a" * 40])
        if report_only:
            args.append("--report-only")
        return args

    def run_gate(self, **options):
        with patch.object(gate.sys, "stdout", io.StringIO()):
            code = gate.main(self.arguments(**options))
        return code, json.loads(self.out.read_text())

    def assert_capability_blocked(self, result):
        floor = {entry["id"]: entry for entry in result["floor"]}
        self.assertEqual(floor["F13"]["status"], "not-run")
        self.assertEqual(result["decision"], "incomplete")
        self.assertTrue(
            all(
                entry["status"] == "pass"
                for key, entry in floor.items()
                if key != "F13"
            ),
            floor,
        )

    def test_old_floors_and_builder_success_claims_cannot_qualify_capabilities(self):
        code, result = self.run_gate()
        self.assertEqual(code, 1)
        self.assert_capability_blocked(result)
        self.assertEqual(result["release_tier"], "tested")
        self.assertTrue(
            next(item for item in result["conditions"] if item["id"] == "H3")["holds"]
        )

    def test_report_only_zero_exit_preserves_the_blocked_decision(self):
        code, result = self.run_gate(report_only=True)
        self.assertEqual(code, 0)
        self.assert_capability_blocked(result)

    def test_owner_authorization_cannot_waive_missing_qualification(self):
        # Test-only crypto boundaries: this never supplies a production key or
        # a public flag that can turn unavailable qualification into a pass.
        _commit(self.repo, {gate.SIGNERS_REL: "# test-only anchor\n"})
        with (
            patch.object(gate, "verify_signers_chain", return_value=("fixture", [])),
            patch.object(gate, "verify_buckets_signature", return_value="owner"),
            patch.object(gate, "verify_tag", return_value=None),
            patch.object(gate, "verify_signoff", return_value=set()),
        ):
            code, result = self.run_gate(dry=False)
        self.assertEqual(code, 1)
        self.assertTrue(
            all(entry["status"] == "pass" for entry in result["authorization"])
        )
        self.assert_capability_blocked(result)

    def test_registry_name_changes_do_not_opt_out(self):
        manifest = (
            (self.pkg / "Cargo.toml")
            .read_text()
            .replace("coding_adventures_ct_compare", "renamed")
        )
        _commit(self.repo, {self.package + "/Cargo.toml": manifest})
        with patch.object(gate.sys, "stdout", io.StringIO()):
            self.assertEqual(
                gate.main(
                    [
                        "--repo-root",
                        str(self.repo),
                        "assurance",
                        "--package",
                        self.package,
                    ]
                ),
                0,
            )
        _commit(
            self.repo,
            {self.package + "/ASSURANCE.md": (self.pkg / "ASSURANCE.md").read_text()},
        )
        self.prepare_artifact("renamed")
        _, result = self.run_gate()
        self.assert_capability_blocked(result)

    def test_supported_language_lanes_remain_unqualified(self):
        repo = Path(__file__).resolve().parents[3]
        for language, name, version in [
            ("rust", "ct-compare", "0.1.0"),
            ("typescript", "ct-compare", "0.2.0"),
        ]:
            with self.subTest(language=language):
                result = gate.run_check(
                    gate.Context(
                        repo=repo,
                        pkg_rel=f"code/packages/{language}/{name}",
                        lang=language,
                        version=version,
                        dry_run=True,
                        signers_ref="HEAD",
                        jail_live=True,
                    )
                )
                floor = {entry["id"]: entry for entry in result["floor"]}
                self.assertEqual(floor["F13"]["status"], "not-run")
                self.assertNotIn(result["decision"], ("publishable", "dry-run-pass"))

    def test_no_public_qualification_pass_or_opt_out_flag_exists(self):
        for option in [
            "--capability-qualified",
            "--skip-capabilities",
            "--allow-unqualified",
        ]:
            with (
                self.subTest(option=option),
                patch.object(gate.sys, "stderr", io.StringIO()),
                self.assertRaises(SystemExit) as error,
            ):
                gate.main([*self.arguments(), option])
            self.assertEqual(error.exception.code, 2)

    def test_actual_attestation_guard_rejects_report_only_output(self):
        code, result = self.run_gate(report_only=True)
        self.assertEqual(code, 0)
        self.assert_capability_blocked(result)
        workflow = (
            Path(__file__).resolve().parents[3] / ".github/workflows/publish.yml"
        ).read_text()
        start = workflow.index(
            "      - name: Refuse unless the artifact is the one the judge passed"
        )
        run = workflow.index("        run: |\n", start) + len("        run: |\n")
        end = workflow.index("\n      - name:", run)
        script = textwrap.dedent(workflow[run:end])
        judged = self.root / "judged"
        judged.mkdir()
        (judged / "gate.json").write_text(json.dumps(result))
        (judged / self.artifact.name).write_bytes(self.artifact.read_bytes())
        # Only execute the inspected refusal step, with no token/owner env.
        guard = subprocess.run(
            ["bash", "-euo", "pipefail", "-c", script],
            cwd=self.root,
            env={"PATH": "/usr/bin:/bin", "ARTIFACT_FILE": self.artifact.name},
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertNotEqual(guard.returncode, 0)
        self.assertIn("judge decision incomplete", guard.stdout)


if __name__ == "__main__":
    unittest.main()
