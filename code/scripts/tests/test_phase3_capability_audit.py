"""Cross-stack Phase 3 capability manifest and warrant closure tests (VER-W17-B)."""

from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path

import jsonschema

REPO_ROOT = Path(__file__).resolve().parents[3]
SCHEMA_PATH = REPO_ROOT / "code/specs/schemas/required_capabilities.schema.json"
PY_ANALYZER_SRC = REPO_ROOT / "code/packages/python/ca-capability-analyzer/src"

PHASE3_CORE_PACKAGES = (
    "daw-envelope-lfo",
    "daw-mixer",
    "midi-core",
    "daw-timeline",
    "daw-eq-dynamics",
    "daw-time-fx",
    "synth-subtractive",
    "synth-fm-wavetable",
    "synth-physical-granular",
    "indian-music-theory",
    "indian-plucked-drone",
    "indian-wind-bowed-reed",
    "indian-percussion",
)

PHASE3_NATIVE_PACKAGES = (
    "daw-envelope-lfo",
    "daw-mixer",
    "midi-core",
    "daw-eq-dynamics",
    "daw-time-fx",
    "synth-subtractive",
    "synth-fm-wavetable",
    "synth-physical-granular",
    "indian-music-theory",
    "indian-plucked-drone",
    "indian-wind-bowed-reed",
    "indian-percussion",
)

PHASE3_EXACT_DOMAIN_CRATES = (
    "midi-core",
    "daw-timeline",
    "indian-music-theory",
)


class Phase3CapabilityAuditTest(unittest.TestCase):
    """Verify all 63 Phase 3 packages stay pure, schema-valid, and warrant-identical."""

    @classmethod
    def setUpClass(cls) -> None:
        cls.schema = json.loads(SCHEMA_PATH.read_text(encoding="utf-8"))
        jsonschema.Draft202012Validator.check_schema(cls.schema)
        cls.validator = jsonschema.Draft202012Validator(cls.schema)

    def _assert_manifest_and_warrant(self, lang: str, pkg_name: str) -> None:
        pkg_dir = REPO_ROOT / "code/packages" / lang / pkg_name
        self.assertTrue(pkg_dir.is_dir(), f"missing package directory: {pkg_dir}")

        manifest_path = pkg_dir / "required_capabilities.json"
        self.assertTrue(manifest_path.is_file(), f"missing manifest: {manifest_path}")
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        self.validator.validate(manifest)
        self.assertEqual(f"{lang}/{pkg_name}", manifest["package"])
        self.assertEqual([], manifest["capabilities"])
        self.assertEqual([], manifest.get("banned_construct_exceptions", []))

        warrants = sorted(pkg_dir.glob("*.warrant"))
        self.assertEqual(
            1,
            len(warrants),
            f"{lang}/{pkg_name} expected exactly one .warrant file, found {warrants}",
        )
        spec_warrant = REPO_ROOT / "code/specs" / f"{pkg_name}.warrant"
        self.assertTrue(spec_warrant.is_file(), f"missing canonical spec: {spec_warrant}")
        self.assertEqual(
            spec_warrant.read_bytes(),
            warrants[0].read_bytes(),
            f"{lang}/{pkg_name} warrant drifted from {spec_warrant}",
        )

    def test_all_39_rust_python_typescript_manifests_and_warrants(self) -> None:
        for lang in ("rust", "python", "typescript"):
            for pkg_name in PHASE3_CORE_PACKAGES:
                with self.subTest(lang=lang, package=pkg_name):
                    self._assert_manifest_and_warrant(lang, pkg_name)

    def test_all_24_c_and_cpp_manifests_and_warrants(self) -> None:
        for lang in ("c", "cpp"):
            for pkg_name in PHASE3_NATIVE_PACKAGES:
                with self.subTest(lang=lang, package=pkg_name):
                    self._assert_manifest_and_warrant(lang, pkg_name)

    def test_all_13_python_phase3_packages_pass_analyzer_strict(self) -> None:
        if str(PY_ANALYZER_SRC) not in sys.path:
            sys.path.insert(0, str(PY_ANALYZER_SRC))
        from coding_adventures_ca_capability_analyzer.analyzer import analyze_package

        for pkg_name in PHASE3_CORE_PACKAGES:
            with self.subTest(package=pkg_name):
                report = analyze_package(
                    REPO_ROOT / "code/packages/python" / pkg_name,
                    strict=True,
                )
                self.assertTrue(report.passed, report.render_text())
                self.assertEqual(frozenset(), report.capabilities_declared)
                self.assertEqual(frozenset(), report.capabilities_detected)
                self.assertEqual(frozenset(), report.undeclared_capabilities)
                self.assertEqual((), report.findings)

    def test_exact_domain_crates_carry_ver15_and_ver24_artifacts(self) -> None:
        for pkg_name in PHASE3_EXACT_DOMAIN_CRATES:
            with self.subTest(package=pkg_name):
                pkg_dir = REPO_ROOT / "code/packages/rust" / pkg_name
                self.assertTrue((pkg_dir / "src/capabilities.rs").is_file())
                self.assertTrue((pkg_dir / "effect_certificate.json").is_file())
                self.assertTrue((pkg_dir / "assurance_report.json").is_file())
                self.assertTrue((pkg_dir / "evidence.bindings").is_file())


if __name__ == "__main__":
    unittest.main()
