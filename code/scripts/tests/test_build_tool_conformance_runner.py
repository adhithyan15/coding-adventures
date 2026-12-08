from __future__ import annotations

import copy
import hashlib
import io
import json
import os
import re
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from typing import Any
from unittest import mock

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS_DIR))

import build_tool_conformance as runner

FIXTURE_ROOT = runner.DEFAULT_FIXTURE_ROOT
CASES_ROOT = FIXTURE_ROOT / "cases"


def load_case(name: str) -> dict[str, object]:
    return runner.load_document(CASES_ROOT / name)


class StrictJsonTests(unittest.TestCase):
    def assert_parse_error(self, raw: bytes, code: str) -> None:
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.strict_load_bytes(raw)
        self.assertEqual(raised.exception.code, code)

    def test_rejects_ambiguous_and_nonportable_json(self) -> None:
        cases = {
            b'{"domain":"discovery","domain":"execution"}': "JSON_DUPLICATE_KEY",
            b'{"value":NaN}': "JSON_NON_FINITE",
            b'{"value":1.5}': "JSON_FLOAT_FORBIDDEN",
            b'{"value":9007199254740992}': "JSON_INTEGER_RANGE",
            b'{"value":"\\ud800"}': "JSON_UNICODE_SURROGATE",
            b"\xef\xbb\xbf{}": "JSON_BOM_FORBIDDEN",
        }
        for raw, code in cases.items():
            with self.subTest(code=code):
                self.assert_parse_error(raw, code)

    def test_rejects_invalid_utf8_syntax_delimiters_and_top_level_values(
        self,
    ) -> None:
        cases = {
            b'{"value":"\xff"}': "JSON_UTF8_INVALID",
            b"}": "JSON_SYNTAX_INVALID",
            b'{"value":': "JSON_SYNTAX_INVALID",
            b"[]": "JSON_TOP_LEVEL_INVALID",
        }
        for raw, code in cases.items():
            with self.subTest(code=code):
                self.assert_parse_error(raw, code)

    def test_rejects_moderate_and_extreme_depth_with_the_same_code(self) -> None:
        for depth in (65, 1100):
            raw = b'{"value":' + (b"[" * depth) + b"0" + (b"]" * depth) + b"}"
            with self.subTest(depth=depth):
                self.assert_parse_error(raw, "JSON_DEPTH_EXCEEDED")

    def test_rejects_oversized_input_before_decoding(self) -> None:
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.strict_load_bytes(b'{"value":"oversized"}', max_bytes=8)
        self.assertEqual(raised.exception.code, "JSON_INPUT_TOO_LARGE")

    def test_load_document_reports_missing_files(self) -> None:
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.load_document(Path("definitely-not-present.json"))
        self.assertEqual(raised.exception.code, "DOCUMENT_READ_FAILED")

    def test_load_document_bounds_the_file_read_and_rejects_links(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            oversized = root / "oversized.json"
            oversized.write_bytes(b'{"value":"' + (b"x" * 100) + b'"}')
            with self.assertRaises(runner.ConformanceError) as raised:
                runner.load_document(oversized, max_bytes=16)
            self.assertEqual(raised.exception.code, "JSON_INPUT_TOO_LARGE")

            target = root / "target.json"
            target.write_text("{}", encoding="utf-8")
            link = root / "link.json"
            try:
                link.symlink_to(target)
            except OSError:
                return
            with self.assertRaises(runner.ConformanceError) as raised:
                runner.load_document(link)
            self.assertIn(
                raised.exception.code,
                {"DOCUMENT_READ_FAILED", "DOCUMENT_TYPE_INVALID"},
            )

    def test_portable_path_validation_covers_canonical_edge_cases(self) -> None:
        self.assertIsNotNone(runner.portable_path_error(None))
        self.assertIsNotNone(runner.portable_path_error("a" * 513))
        self.assertIsNotNone(runner.portable_path_error("fixtures/e\u0301.txt"))
        self.assertIsNotNone(runner.portable_path_error("fixtures/name."))
        self.assertIsNotNone(runner.portable_path_error("fixtures/COM¹.txt"))
        self.assertIsNotNone(runner.portable_path_error("fixtures/LPT².txt"))
        self.assertIsNone(runner.portable_path_error("fixtures/.hidden"))
        self.assertIsNone(runner.portable_glob_error("src/foo.*"))
        self.assertIsNone(runner.portable_glob_error("src/*.*"))
        self.assertIsNotNone(runner.portable_glob_error("src/foo."))

    def test_portable_glob_character_classes_match_neutral_semantics(self) -> None:
        cases = (
            ("src/[!a].cs", "src/b.cs", True),
            ("src/[!a].cs", "src/a.cs", False),
            ("src/[]].cs", "src/].cs", True),
            ("src/[-a].cs", "src/-.cs", True),
            ("src/[a-].cs", "src/-.cs", True),
            ("src/[a-c].cs", "src/b.cs", True),
            ("src/[.cs", "src/[.cs", True),
            ("src/[^].cs", "src/^.cs", True),
        )
        for pattern, path, expected in cases:
            with self.subTest(pattern=pattern, path=path):
                self.assertEqual(
                    expected,
                    runner._portable_glob_matches(pattern, path),
                )

    def test_schema_validation_never_retrieves_external_references(self) -> None:
        for keyword in ("$ref", "$dynamicRef"):
            schema = {
                "$schema": "https://json-schema.org/draft/2020-12/schema",
                keyword: "http://127.0.0.1:9/schema.json",
            }
            with (
                self.subTest(keyword=keyword),
                mock.patch("urllib.request.urlopen") as retrieve,
                self.assertRaises(runner.ConformanceError) as raised,
            ):
                runner._schema_errors({}, schema)
            self.assertEqual(raised.exception.code, "SCHEMA_REFERENCE_FORBIDDEN")
            retrieve.assert_not_called()

    def setUp(self) -> None:
        runner._check_schema_metadata.cache_clear()

    def test_schema_metadata_cache_rechecks_each_independent_instance(self) -> None:
        import jsonschema

        schema = {"type": "string"}
        original_check = jsonschema.Draft202012Validator.check_schema
        original_iter = jsonschema.Draft202012Validator.iter_errors
        document_validations = []

        def count_document_validation(validator: Any, instance: Any):
            if validator.schema == schema:
                document_validations.append(instance)
            return original_iter(validator, instance)

        with (
            mock.patch.object(
                jsonschema.Draft202012Validator,
                "check_schema",
                side_effect=original_check,
            ) as check_schema,
            mock.patch.object(
                jsonschema.Draft202012Validator,
                "iter_errors",
                autospec=True,
                side_effect=count_document_validation,
            ) as iter_errors,
        ):
            self.assertEqual(runner._schema_errors("valid", schema), [])
            self.assertEqual(len(runner._schema_errors(42, {"type": "string"})), 1)

        check_schema.assert_called_once()
        self.assertEqual(len(document_validations), 2)
        self.assertGreaterEqual(iter_errors.call_count, 2)
        self.assertEqual(runner._check_schema_metadata.cache_info().hits, 1)

    def test_mutating_warmed_nested_refs_is_checked_before_cache_lookup(self) -> None:
        schema = {"properties": {"nested": {"$ref": "#/$defs/value"}}}
        schema["$defs"] = {"value": {"type": "string"}}
        self.assertEqual(runner._schema_errors({"nested": "ok"}, schema), [])

        schema["properties"]["nested"]["$ref"] = "https://example.invalid/schema"
        with self.assertRaises(runner.ConformanceError) as raised:
            runner._schema_errors({"nested": "ok"}, schema)
        self.assertEqual(raised.exception.code, "SCHEMA_REFERENCE_FORBIDDEN")

    def test_mutating_warmed_nested_dynamic_ref_is_checked_before_cache_lookup(self) -> None:
        schema = {
            "$dynamicAnchor": "node",
            "properties": {"nested": {"$dynamicRef": "#node"}},
        }
        self.assertEqual(runner._schema_errors({"nested": {"nested": {}}}, schema), [])

        schema["properties"]["nested"]["$dynamicRef"] = (
            "https://example.invalid/schema"
        )
        with self.assertRaises(runner.ConformanceError) as raised:
            runner._schema_errors({"nested": "ok"}, schema)
        self.assertEqual(raised.exception.code, "SCHEMA_REFERENCE_FORBIDDEN")

    def test_failed_metadata_check_is_not_cached(self) -> None:
        import jsonschema

        schema = {"type": 7}
        original_check = jsonschema.Draft202012Validator.check_schema
        with mock.patch.object(
            jsonschema.Draft202012Validator,
            "check_schema",
            side_effect=original_check,
        ) as check_schema:
            for _ in range(2):
                with self.assertRaises(runner.ConformanceError) as raised:
                    runner._schema_errors("value", schema)
                self.assertEqual(raised.exception.code, "SCHEMA_VALIDATION_FAILED")
        self.assertEqual(check_schema.call_count, 2)
        self.assertEqual(runner._check_schema_metadata.cache_info().currsize, 0)

    def test_metadata_diagnostics_keep_schema_keyword_order(self) -> None:
        schema = {"enum": ["text"], "type": "string"}
        errors = runner._schema_errors(3, schema)
        self.assertIn("is not one of", errors[0])

        reverse_schema = {"type": "string", "enum": ["text"]}
        reverse_errors = runner._schema_errors(3, reverse_schema)
        self.assertIn("is not of type 'string'", reverse_errors[0])

    def test_finite_float_schema_is_snapshot_eligible(self) -> None:
        schema = {"minimum": 1.5}
        detached, snapshot = runner._schema_snapshot(schema)
        self.assertEqual(detached, schema)
        self.assertIsNot(detached, schema)
        self.assertEqual(snapshot, b'{"minimum":1.5}')

    def test_string_subclass_with_coercible_metaclass_is_not_snapshotted(self) -> None:
        class CoercibleMeta(type):
            def __eq__(cls, other: object) -> bool:
                return other is int

        class CoercibleString(str, metaclass=CoercibleMeta):
            pass

        self.assertIsNone(
            runner._schema_snapshot({"description": CoercibleString("text")})
        )

    def test_exotic_schema_values_keep_uncached_legacy_validation(self) -> None:
        import jsonschema

        class DictSubclass(dict):
            pass

        cases = (
            (
                "tuple",
                {"type": ("string", "integer")},
                1,
                "SCHEMA_VALIDATION_FAILED",
            ),
            (
                "non-string key",
                {"properties": {1: {"type": "string"}}},
                1,
                None,
            ),
            ("dict subclass", DictSubclass({"type": "string"}), "ok", None),
            ("non-finite float", {"minimum": float("nan")}, 1, None),
            ("unpaired surrogate", {"description": "\ud800"}, 1, None),
            ("huge integer", {"const": 10**5000}, 10**5000, None),
        )
        original_check = jsonschema.Draft202012Validator.check_schema
        with (
            mock.patch.object(
                jsonschema.Draft202012Validator,
                "check_schema",
                side_effect=original_check,
            ) as check_schema,
            mock.patch.object(runner, "_check_schema_metadata") as cached_check,
        ):
            for label, schema, instance, expected_error in cases:
                with self.subTest(label=label):
                    if expected_error is None:
                        self.assertEqual(runner._schema_errors(instance, schema), [])
                    else:
                        with self.assertRaises(runner.ConformanceError) as raised:
                            runner._schema_errors(instance, schema)
                        self.assertEqual(raised.exception.code, expected_error)
        self.assertEqual(check_schema.call_count, len(cases))
        cached_check.assert_not_called()

    def test_oversized_schema_bypasses_cache_but_validates(self) -> None:
        import jsonschema

        schema = {"description": "x" * runner.MAX_SCHEMA_CACHE_KEY_BYTES}
        original_check = jsonschema.Draft202012Validator.check_schema
        with mock.patch.object(
            jsonschema.Draft202012Validator,
            "check_schema",
            side_effect=original_check,
        ) as check_schema:
            self.assertEqual(runner._schema_errors({}, schema), [])
        check_schema.assert_called_once()
        self.assertEqual(runner._check_schema_metadata.cache_info().currsize, 0)

    def test_success_cache_is_bounded_and_evicts_oldest_schema(self) -> None:
        cache_size = runner._check_schema_metadata.cache_parameters()["maxsize"]
        assert isinstance(cache_size, int)
        self.assertEqual(cache_size, 16)
        for index in range(cache_size + 1):
            self.assertEqual(
                runner._schema_errors(index, {"const": index}),
                [],
            )
        self.assertEqual(runner._schema_errors(0, {"const": 0}), [])
        info = runner._check_schema_metadata.cache_info()
        self.assertEqual(info.currsize, cache_size)
        self.assertEqual(info.misses, cache_size + 2)

    def test_validator_is_fresh_for_each_schema_error_call(self) -> None:
        import jsonschema

        original_iter = jsonschema.Draft202012Validator.iter_errors
        seen_schemas: list[Any] = []
        seen_validators: list[Any] = []

        def capture_validator_schema(validator: Any, instance: Any):
            if validator.schema == {"type": "string"}:
                seen_schemas.append(validator.schema)
                seen_validators.append(validator)
            return original_iter(validator, instance)

        with mock.patch.object(
            jsonschema.Draft202012Validator,
            "iter_errors",
            autospec=True,
            side_effect=capture_validator_schema,
        ):
            caller_schema = {"type": "string"}
            runner._schema_errors("one", caller_schema)
            runner._schema_errors("two", caller_schema)

        self.assertEqual(len(seen_schemas), 2)
        self.assertIsNot(seen_schemas[0], caller_schema)
        self.assertIsNot(seen_schemas[1], caller_schema)
        self.assertIsNot(seen_schemas[0], seen_schemas[1])
        self.assertIsNot(seen_validators[0], seen_validators[1])


class CorpusTests(unittest.TestCase):
    def test_checked_in_corpus_and_manifest_validate(self) -> None:
        summary = runner.validate_corpus(FIXTURE_ROOT)

        self.assertEqual(summary["schema_version"], 1)
        # Keep this pin in sync with every reviewed shared-corpus addition.
        self.assertEqual(summary["case_count"], 209)
        self.assertEqual(summary["implementation_count"], 16)
        self.assertEqual(summary["established_languages"], 15)
        self.assertEqual(summary["execution_case_count"], 0)
        self.assertEqual(summary["front_door_count"], 12)
        self.assertEqual(summary["adapter_ready_count"], 0)
        self.assertEqual(summary["conformance_run_count"], 0)
        self.assertEqual(summary["conformance_status"], "not-run")
        self.assertEqual(summary["source_input_language_count"], 23)
        self.assertEqual(len(summary["source_input_registry_sha256"]), 64)
        self.assertEqual(summary["repository_source_boundary_count"], 46)
        self.assertEqual(summary["repository_source_input_count"], 61)
        self.assertEqual(len(summary["repository_source_boundary_sha256"]), 64)
        self.assertEqual(
            summary["domains"],
            [
                "cargo_manifest_snapshot",
                "ci_gate_selection",
                "cli",
                "diff_selection",
                "discovery",
                "graph",
                "hashing_cache",
                "plan",
                "resolution",
                "sharding",
                "source_collection",
                "starlark",
                "toolchain_detection",
                "validation",
            ],
        )

    def test_manifest_classifies_every_established_front_door(self) -> None:
        manifest = runner.load_document(FIXTURE_ROOT / "implementations.json")
        implementations = {
            item["language"]: item for item in manifest["implementations"]
        }
        established = {
            language
            for language, item in implementations.items()
            if item["lane_status"] == "established"
        }
        present = {
            language
            for language, item in implementations.items()
            if item["implementation_status"] in {"present", "shared_engine"}
        }
        missing = {
            language
            for language, item in implementations.items()
            if item["implementation_status"] == "missing"
        }

        self.assertEqual(established, set(runner.ESTABLISHED_LANGUAGES))
        self.assertEqual(
            present,
            {
                "csharp",
                "elixir",
                "fsharp",
                "go",
                "haskell",
                "lua",
                "perl",
                "python",
                "ruby",
                "rust",
                "swift",
                "typescript",
            },
        )
        self.assertEqual(missing, {"dart", "java", "kotlin", "ocaml"})
        self.assertEqual(implementations["fsharp"]["shared_engine"], "csharp")
        self.assertEqual(implementations["ocaml"]["lane_status"], "emerging")

    def test_language_source_input_registry_is_closed_and_canonical(self) -> None:
        schema = runner.load_document(
            FIXTURE_ROOT / "language-source-input-registry.schema.json"
        )
        registry = runner.load_document(
            FIXTURE_ROOT / "language-source-input-registry.json"
        )
        summary = runner._validate_source_input_registry(registry, schema)

        self.assertEqual(summary["language_count"], 23)
        self.assertEqual(
            {entry["language"] for entry in registry["languages"]},
            set(runner.CLI_LANGUAGES) - {"all"},
        )
        self.assertEqual(
            registry["universal_inputs"]["root_exact_basenames"],
            ["required_capabilities.json"],
        )
        self.assertEqual(
            registry["universal_inputs"]["build_filenames"],
            [
                "BUILD",
                "BUILD_linux",
                "BUILD_mac",
                "BUILD_mac_and_linux",
                "BUILD_windows",
            ],
        )
        self.assertEqual(
            registry["universal_inputs"]["generated_directory_components"],
            sorted(
                runner.SOURCE_COLLECTION_SKIP_COMPONENTS,
                key=lambda value: value.encode("utf-8"),
            ),
        )
        by_language = {entry["language"]: entry for entry in registry["languages"]}

        def scoped(language: str, rule_id: str) -> dict[str, object]:
            return next(
                rule
                for rule in by_language[language]["scoped_inputs"]
                if rule["id"] == rule_id
            )

        self.assertIn(".cs", by_language["csharp"]["recursive_suffixes"])
        self.assertIn(".fs", by_language["fsharp"]["recursive_suffixes"])
        self.assertIn(".java", by_language["java"]["recursive_suffixes"])
        self.assertIn(".kt", by_language["kotlin"]["recursive_suffixes"])
        self.assertIn(".dart", by_language["dart"]["recursive_suffixes"])
        self.assertIn(".ml", by_language["ocaml"]["recursive_suffixes"])
        self.assertIn("spec.json", by_language["go"]["root_exact_basenames"])
        self.assertIn("basename.json", by_language["go"]["root_exact_basenames"])
        self.assertIn("tools/run.sh", by_language["c"]["root_exact_relative_paths"])
        self.assertIn(
            "regen-embedded-grammars.sh",
            by_language["swift"]["root_exact_relative_paths"],
        )
        self.assertTrue(by_language["dart"]["scoped_inputs"])
        self.assertTrue(by_language["rust"]["scoped_inputs"])
        self.assertTrue(by_language["swift"]["scoped_inputs"])
        self.assertTrue(by_language["typescript"]["scoped_inputs"])
        self.assertIn(
            "android/gradle/wrapper/gradle-wrapper.properties",
            by_language["dart"]["root_exact_relative_paths"],
        )
        dart_android = next(
            rule
            for rule in by_language["dart"]["scoped_inputs"]
            if rule["id"] == "dart-flutter-android-host-inputs"
        )
        self.assertNotIn(".properties", dart_android["suffixes"])
        self.assertIn(
            ".csproj",
            next(
                rule
                for rule in by_language["csharp"]["scoped_inputs"]
                if rule["id"] == "csharp-tests-project-inputs"
            )["suffixes"],
        )
        self.assertIn(
            ".csproj",
            next(
                rule
                for rule in by_language["csharp"]["scoped_inputs"]
                if rule["id"] == "csharp-winui-project-inputs"
            )["suffixes"],
        )
        self.assertIn(
            "gradle/wrapper/gradle-wrapper.properties",
            by_language["kotlin"]["root_exact_relative_paths"],
        )
        self.assertIn(
            ".ts",
            next(
                rule
                for rule in by_language["mosaic"]["scoped_inputs"]
                if rule["id"] == "mosaic-host-source-inputs"
            )["suffixes"],
        )
        self.assertIn(
            ".rs",
            next(
                rule
                for rule in by_language["mosaic"]["scoped_inputs"]
                if rule["id"] == "mosaic-tests-source-inputs"
            )["suffixes"],
        )
        self.assertIn("py.typed", by_language["python"]["recursive_exact_basenames"])
        self.assertIn(
            ".tw",
            next(
                rule
                for rule in by_language["python"]["scoped_inputs"]
                if rule["id"] == "python-package-resource-inputs"
            )["suffixes"],
        )
        self.assertIn(
            ".alg",
            next(
                rule
                for rule in by_language["python"]["scoped_inputs"]
                if rule["id"] == "python-tests-resource-inputs"
            )["suffixes"],
        )
        self.assertIn(
            ".swift",
            next(
                rule
                for rule in by_language["rust"]["scoped_inputs"]
                if rule["id"] == "rust-template-source-inputs"
            )["suffixes"],
        )
        self.assertNotIn(
            "js/smoke.mjs",
            by_language["rust"]["root_exact_relative_paths"],
        )
        engram_inputs = next(
            item
            for item in by_language["rust"]["package_exact_inputs"]
            if item["id"] == "rust-engram-wasm-build-inputs"
        )
        self.assertEqual(
            engram_inputs["package_root"],
            "code/packages/rust/engram-wasm",
        )
        self.assertEqual(
            engram_inputs["paths"],
            [
                "js/engram-mosaic-host-wasm.mjs",
                "js/smoke.mjs",
            ],
        )
        self.assertIn(
            ".csproj",
            next(
                rule
                for rule in by_language["rust"]["scoped_inputs"]
                if rule["id"] == "rust-test-host-inputs"
            )["suffixes"],
        )
        self.assertIn(
            ".mil",
            next(
                rule
                for rule in by_language["rust"]["scoped_inputs"]
                if rule["id"] == "rust-mosaic-package-inputs"
            )["suffixes"],
        )
        self.assertIn(
            ".json",
            next(
                rule
                for rule in by_language["typescript"]["scoped_inputs"]
                if rule["id"] == "typescript-test-resource-inputs"
            )["suffixes"],
        )
        self.assertIn(".csv", scoped("go", "go-testdata-resource-inputs")["suffixes"])
        self.assertIn(".wasm", scoped("dart", "dart-test-resource-inputs")["suffixes"])
        self.assertIn(
            ".json", scoped("elixir", "elixir-test-resource-inputs")["suffixes"]
        )
        self.assertIn(
            ".csv", scoped("fsharp", "fsharp-tests-project-inputs")["suffixes"]
        )
        self.assertIn(".json", scoped("lua", "lua-tests-resource-inputs")["suffixes"])
        self.assertIn(".csv", scoped("perl", "perl-test-resource-inputs")["suffixes"])
        self.assertIn(".json", scoped("ruby", "ruby-test-resource-inputs")["suffixes"])
        self.assertIn(".py", scoped("ruby", "ruby-test-resource-inputs")["suffixes"])
        self.assertIn(".toml", scoped("ruby", "ruby-test-resource-inputs")["suffixes"])
        self.assertIn(".ts", scoped("rust", "rust-tests-resource-inputs")["suffixes"])
        self.assertIn(".wast", scoped("rust", "rust-tests-resource-inputs")["suffixes"])
        self.assertIn(
            ".lattice",
            scoped("typescript", "typescript-source-resource-inputs")["suffixes"],
        )
        self.assertIn(
            "grammar-tools.cli.json",
            scoped("typescript", "typescript-program-config-inputs")["exact_basenames"],
        )

    def test_repository_source_input_boundary_is_closed_and_canonical(self) -> None:
        source_registry = runner.load_document(
            FIXTURE_ROOT / "language-source-input-registry.json"
        )
        schema = runner.load_document(
            FIXTURE_ROOT / "repository-source-input-boundary.schema.json"
        )
        boundary = runner.load_document(
            FIXTURE_ROOT / "repository-source-input-boundary.json"
        )
        summary = runner._validate_repository_source_input_boundary(
            boundary,
            schema,
            source_registry,
        )

        self.assertEqual(
            summary,
            {
                "boundary_count": 46,
                "input_count": 61,
                "scope_count": 519,
                "authorization_count": 540,
            },
        )
        self.assertEqual(
            runner.repository_source_input_boundary_digest(boundary),
            "04361eaa64744cd90d8146003bf396062756544d4c596ef5aac53be9f8d2bcd0",
        )
        by_id = {entry["id"]: entry for entry in boundary["boundaries"]}
        dart_hash_map = by_id["dart-hash-map-v1-corpus-input"]
        self.assertEqual(
            dart_hash_map["applies_to"]["exact_roots"],
            ["code/packages/dart/hash-map"],
        )
        self.assertEqual(
            dart_hash_map["inputs"],
            [{"path": "code/specs/fixtures/hash-map-v1/cases.json", "role": "cross_package_exact"}],
        )
        game_input_frame_inputs = by_id[
            "repository-typescript-game-input-frame-corpus-inputs"
        ]
        self.assertEqual(
            game_input_frame_inputs["applies_to"]["exact_roots"],
            ["code/packages/typescript/game-input-frame"],
        )
        self.assertEqual(
            [item["path"] for item in game_input_frame_inputs["inputs"]],
            [
                ".cargo/config.toml",
                "code/specs/fixtures/game-input-frame-v1/cases.json",
            ],
        )
        self.assertEqual(
            by_id["rust-typescript-game-input-frame-proof-workspace-inputs"][
                "input_origin"
            ],
            "rust",
        )
        self.assertEqual(
            [
                item["path"]
                for item in by_id[
                    "rust-typescript-game-input-frame-proof-workspace-inputs"
                ]["inputs"]
            ],
            [
                "code/packages/rust/.cargo/config.toml",
                "code/packages/rust/Cargo.lock",
                "code/packages/rust/Cargo.toml",
            ],
        )
        game_clock_inputs = by_id["repository-rust-game-clock-inputs"]
        self.assertEqual(
            game_clock_inputs["applies_to"]["exact_roots"],
            ["code/packages/rust/game-clock"],
        )
        self.assertEqual(
            [item["path"] for item in game_clock_inputs["inputs"]],
            [
                ".cargo/config.toml",
                "code/specs/fixtures/game-clock-v1/cases.json",
                "code/specs/game-clock.warrant",
            ],
        )
        self.assertEqual(
            [item["path"] for item in by_id["rust-game-clock-cargo-lock"]["inputs"]],
            ["code/packages/rust/Cargo.lock"],
        )
        self.assertEqual(
            by_id["rust-root-workspace-manifest"]["applies_to"]["excluded_roots"],
            [
                "code/packages/rust/erl-nif-bridge",
                "code/packages/rust/lua-bridge",
                "code/packages/rust/node-bridge",
                "code/packages/rust/os-kernel",
                "code/packages/rust/perl-bridge",
                "code/packages/rust/python-bridge",
                "code/packages/rust/ruby-bridge",
            ],
        )
        self.assertEqual(
            by_id["typescript-program-workspace-configuration"]["inputs"],
            [
                {
                    "path": "code/packages/typescript/tsconfig.base.json",
                    "role": "cross_package_exact",
                }
            ],
        )
        self.assertEqual(
            [
                item["path"]
                for item in by_id["typescript-visicalc-deno-cross-package-inputs"][
                    "inputs"
                ]
            ],
            [
                "code/programs/typescript/visicalc-html/index.html",
            ],
        )
        tracked_paths = {
            item["path"] for entry in boundary["boundaries"] for item in entry["inputs"]
        }
        staged = (
            subprocess.run(
                ["git", "ls-files", "--stage", "-z", "--", *sorted(tracked_paths)],
                cwd=runner.REPO_ROOT,
                check=True,
                capture_output=True,
            )
            .stdout.rstrip(b"\0")
            .split(b"\0")
        )
        listed: set[str] = set()
        for record in staged:
            header, raw_path = record.split(b"\t", 1)
            mode = header.split(b" ", 1)[0]
            self.assertIn(mode, {b"100644", b"100755"})
            listed.add(raw_path.decode("utf-8"))
        self.assertEqual(listed, tracked_paths)
        candidate_hex_limit = runner.load_document(
            FIXTURE_ROOT / "pure-domains.schema.json"
        )["$defs"]["repository_source_candidate_file"]["properties"]["content_hex"][
            "maxLength"
        ]
        largest_input_bytes = max(
            (runner.REPO_ROOT / path).stat().st_size for path in tracked_paths
        )
        self.assertLessEqual(largest_input_bytes * 2, candidate_hex_limit)
        self.assertLess(
            largest_input_bytes * 2,
            runner.MAX_REPOSITORY_SOURCE_DOCUMENT_BYTES,
        )
        for program in ("ircd", "macsyma-browser-repl"):
            tsconfig = (
                runner.REPO_ROOT
                / "code"
                / "programs"
                / "typescript"
                / program
                / "tsconfig.json"
            ).read_text(encoding="utf-8")
            self.assertIn("../../../packages/typescript/tsconfig.base.json", tsconfig)
        visicalc_deno = (
            runner.REPO_ROOT
            / "code"
            / "programs"
            / "typescript"
            / "visicalc-deno"
            / "main.ts"
        ).read_text(encoding="utf-8")
        self.assertIn('from "../visicalc-html/index.html"', visicalc_deno)
        self.assertIn(
            'from "../visicalc-html/vendor/spreadsheet-engine-wasm.js"',
            visicalc_deno,
        )

        # Every boundary whose roots are *derived* from the repository (every
        # Rust crate that loads rust_library.star, every TypeScript workspace
        # root, ...) is recomputed by the same function that `sync-boundary`
        # uses to rewrite the fixture.  If this fails, a package was added or
        # removed: run
        #   python3 code/scripts/build_tool_conformance.py sync-boundary
        # and commit what it changes.  Do not hand-edit the roots.
        derived_roots = runner.expected_repository_source_exact_roots()
        self.assertGreaterEqual(len(derived_roots), 10)
        for boundary_id, expected_roots in derived_roots.items():
            with self.subTest(boundary=boundary_id):
                self.assertEqual(
                    by_id[boundary_id]["applies_to"]["exact_roots"],
                    expected_roots,
                    "repository-source-input-boundary.json is out of sync with "
                    "the repository; run `python3 "
                    "code/scripts/build_tool_conformance.py sync-boundary`",
                )
        grammar_build = (
            runner.REPO_ROOT / "code/packages/typescript/human-language-data/BUILD"
        ).read_text(encoding="utf-8")
        self.assertIn("generate_grammar_cells.py", grammar_build)
        grammar_checker = (
            runner.REPO_ROOT
            / "code/learning/human-languages/data/generate_grammar_cells.py"
        ).read_text(encoding="utf-8")
        self.assertIn("core/grammar-slots.json", grammar_checker)
        self.assertIn("spanish/grammar-cells.json", grammar_checker)
        for language in ("go", "ruby", "rust"):
            fixture_build = (
                runner.REPO_ROOT
                / f"code/programs/{language}/neural-fixture-consumer/BUILD"
            ).read_text(encoding="utf-8")
            self.assertIn("00-weighted-neuron.json", fixture_build)
        required_capabilities_build = (
            runner.REPO_ROOT / "code/packages/rust/required-capabilities-compiler/BUILD"
        ).read_text(encoding="utf-8")
        self.assertIn("required_capabilities.json", required_capabilities_build)
        exact_roots_without_build = set()
        for entry in boundary["boundaries"]:
            for exact_root in entry["applies_to"]["exact_roots"]:
                root = runner.REPO_ROOT / exact_root
                if (
                    not (root / "BUILD").is_file()
                    and not (root / "BUILD_windows").is_file()
                ):
                    exact_roots_without_build.add(exact_root)
            for excluded_root in entry["applies_to"]["excluded_roots"]:
                root = runner.REPO_ROOT / excluded_root
                self.assertTrue(
                    (root / "BUILD").is_file() or (root / "BUILD_windows").is_file(),
                    excluded_root,
                )
        self.assertEqual(
            exact_roots_without_build,
            set(),
        )

    def test_repository_source_input_boundary_rejects_drift_and_collisions(
        self,
    ) -> None:
        source_registry = runner.load_document(
            FIXTURE_ROOT / "language-source-input-registry.json"
        )
        schema = runner.load_document(
            FIXTURE_ROOT / "repository-source-input-boundary.schema.json"
        )
        canonical = runner.load_document(
            FIXTURE_ROOT / "repository-source-input-boundary.json"
        )
        # The size limits are exercised relative to the real corpus, so adding
        # a root never needs a matching bump here.
        canonical_summary = runner._validate_repository_source_input_boundary(
            canonical, schema, source_registry
        )

        def boundary_by_id(document: dict[str, object], boundary_id: str):
            return next(
                entry for entry in document["boundaries"] if entry["id"] == boundary_id
            )

        mutations: list[tuple[str, dict[str, object], str]] = []
        wrong_digest = copy.deepcopy(canonical)
        wrong_digest["language_source_input_registry_sha256"] = "0" * 64
        mutations.append(
            (
                "wrong-language-registry",
                wrong_digest,
                "REPOSITORY_SOURCE_REGISTRY_DIGEST_MISMATCH",
            )
        )
        unordered = copy.deepcopy(canonical)
        unordered["boundaries"][0], unordered["boundaries"][1] = (
            unordered["boundaries"][1],
            unordered["boundaries"][0],
        )
        mutations.append(
            ("unordered-boundaries", unordered, "REPOSITORY_SOURCE_NOT_CANONICAL")
        )
        duplicate_path = copy.deepcopy(canonical)
        boundary_by_id(duplicate_path, "rust-root-workspace-manifest")["inputs"].append(
            {"path": "code/packages/rust/cargo.toml", "role": "shared_ancestor"}
        )
        mutations.append(
            ("casefold-path-alias", duplicate_path, "REPOSITORY_SOURCE_INPUT_COLLISION")
        )
        generated_as_shared = copy.deepcopy(canonical)
        boundary_by_id(generated_as_shared, "rust-cargo-target-configuration")[
            "inputs"
        ][0] = {
            "path": "code/packages/rust/.cargo/config.toml",
            "role": "shared_ancestor",
        }
        mutations.append(
            (
                "generated-as-shared",
                generated_as_shared,
                "REPOSITORY_SOURCE_ROLE_INVALID",
            )
        )
        package_nested_shared = copy.deepcopy(canonical)
        boundary_by_id(package_nested_shared, "typescript-workspace-configuration")[
            "inputs"
        ][0]["path"] = "code/packages/typescript/hash-functions/private.config"
        mutations.append(
            (
                "package-nested-shared",
                package_nested_shared,
                "REPOSITORY_SOURCE_ROLE_INVALID",
            )
        )
        nearby_root_cargo_input = copy.deepcopy(canonical)
        boundary_by_id(
            nearby_root_cargo_input,
            "repository-typescript-game-input-frame-corpus-inputs",
        )["inputs"][0]["path"] = ".cargo/other.toml"
        mutations.append(
            (
                "nearby-root-cargo-input",
                nearby_root_cargo_input,
                "REPOSITORY_SOURCE_ROLE_INVALID",
            )
        )
        nearby_fixed_point_cargo_input = copy.deepcopy(canonical)
        boundary_by_id(
            nearby_fixed_point_cargo_input,
            "repository-rust-fixed-point-q16-inputs",
        )["inputs"][0]["path"] = ".cargo/config.toml.bak"
        mutations.append(
            (
                "nearby-fixed-point-root-cargo-input",
                nearby_fixed_point_cargo_input,
                "REPOSITORY_SOURCE_ROLE_INVALID",
            )
        )
        nearby_game_clock_cargo_input = copy.deepcopy(canonical)
        boundary_by_id(
            nearby_game_clock_cargo_input, "repository-rust-game-clock-inputs"
        )["inputs"][0]["path"] = ".cargo/config.toml.bak"
        mutations.append(
            (
                "nearby-game-clock-root-cargo-input",
                nearby_game_clock_cargo_input,
                "REPOSITORY_SOURCE_ROLE_INVALID",
            )
        )
        cross_inside_consumer = copy.deepcopy(canonical)
        boundary_by_id(
            cross_inside_consumer, "typescript-program-workspace-configuration"
        )["inputs"][0]["path"] = "code/programs/typescript/ircd/tsconfig.json"
        mutations.append(
            (
                "cross-inside-consumer",
                cross_inside_consumer,
                "REPOSITORY_SOURCE_ROLE_INVALID",
            )
        )
        unsorted_roots = copy.deepcopy(canonical)
        roots = boundary_by_id(unsorted_roots, "haskell-workspace-project")[
            "applies_to"
        ]["exact_roots"]
        roots[0], roots[1] = roots[1], roots[0]
        mutations.append(
            ("unsorted-roots", unsorted_roots, "REPOSITORY_SOURCE_NOT_CANONICAL")
        )
        casefold_root = copy.deepcopy(canonical)
        roots = boundary_by_id(casefold_root, "lua-workspace-lint-configuration")[
            "applies_to"
        ]["exact_roots"]
        roots.append("code/packages/lua/ZIP")
        mutations.append(
            (
                "casefold-root-alias",
                casefold_root,
                "REPOSITORY_SOURCE_NOT_CANONICAL",
            )
        )
        cross_boundary_root_alias = copy.deepcopy(canonical)
        boundary_by_id(
            cross_boundary_root_alias,
            "repository-human-language-grammar-cell-inputs",
        )["applies_to"]["exact_roots"] = [
            "code/packages/lua/ZIP",
            "code/packages/typescript/human-language-data",
        ]
        mutations.append(
            (
                "cross-boundary-root-casefold-alias",
                cross_boundary_root_alias,
                "REPOSITORY_SOURCE_SCOPE_COLLISION",
            )
        )
        unsorted_descendants = copy.deepcopy(canonical)
        boundary_by_id(unsorted_descendants, "rust-root-workspace-manifest")[
            "applies_to"
        ]["descendant_roots"] = ["code/packages/rust", "code/packages/haskell"]
        mutations.append(
            (
                "unsorted-descendant-roots",
                unsorted_descendants,
                "REPOSITORY_SOURCE_NOT_CANONICAL",
            )
        )
        unsorted_exclusions = copy.deepcopy(canonical)
        exclusions = boundary_by_id(
            unsorted_exclusions, "rust-root-workspace-manifest"
        )["applies_to"]["excluded_roots"]
        exclusions[0], exclusions[1] = exclusions[1], exclusions[0]
        mutations.append(
            (
                "unsorted-excluded-roots",
                unsorted_exclusions,
                "REPOSITORY_SOURCE_NOT_CANONICAL",
            )
        )
        excluded_outside = copy.deepcopy(canonical)
        boundary_by_id(excluded_outside, "rust-root-workspace-manifest")["applies_to"][
            "excluded_roots"
        ] = ["code/packages/typescript/os-kernel"]
        mutations.append(
            (
                "excluded-outside-descendant",
                excluded_outside,
                "REPOSITORY_SOURCE_SCOPE_INVALID",
            )
        )
        redundant_exact = copy.deepcopy(canonical)
        boundary_by_id(redundant_exact, "rust-root-workspace-manifest")["applies_to"][
            "exact_roots"
        ] = ["code/packages/rust/commonmark"]
        mutations.append(
            (
                "redundant-exact-root",
                redundant_exact,
                "REPOSITORY_SOURCE_SCOPE_COLLISION",
            )
        )
        cross_descendants = copy.deepcopy(canonical)
        applies_to = boundary_by_id(
            cross_descendants, "rust-root-workspace-manifest-cross-consumers"
        )["applies_to"]
        applies_to["exact_roots"] = []
        applies_to["descendant_roots"] = ["code/packages/go"]
        mutations.append(
            (
                "cross-package-descendants",
                cross_descendants,
                "REPOSITORY_SOURCE_ROLE_INVALID",
            )
        )
        wrong_input_origin = copy.deepcopy(canonical)
        boundary_by_id(wrong_input_origin, "rust-required-capabilities-input")[
            "input_origin"
        ] = "typescript"
        mutations.append(
            (
                "registered-input-origin-mismatch",
                wrong_input_origin,
                "REPOSITORY_SOURCE_ROLE_INVALID",
            )
        )
        repository_origin_in_lane = copy.deepcopy(canonical)
        boundary_by_id(repository_origin_in_lane, "rust-required-capabilities-input")[
            "input_origin"
        ] = "repository"
        mutations.append(
            (
                "repository-origin-inside-lane",
                repository_origin_in_lane,
                "REPOSITORY_SOURCE_ROLE_INVALID",
            )
        )
        repeated_generated_component = copy.deepcopy(canonical)
        boundary_by_id(repeated_generated_component, "rust-cargo-target-configuration")[
            "inputs"
        ][0]["path"] = "code/packages/rust/.cargo/nested/.cargo/config.toml"
        mutations.append(
            (
                "repeated-generated-component",
                repeated_generated_component,
                "REPOSITORY_SOURCE_ROLE_INVALID",
            )
        )
        case_variant_generated_component = copy.deepcopy(canonical)
        boundary_by_id(
            case_variant_generated_component, "rust-cargo-target-configuration"
        )["inputs"][0]["path"] = "code/packages/rust/.Cargo/config.toml"
        mutations.append(
            (
                "case-variant-generated-component",
                case_variant_generated_component,
                "REPOSITORY_SOURCE_ROLE_INVALID",
            )
        )
        unknown_consumer_lane = copy.deepcopy(canonical)
        boundary_by_id(
            unknown_consumer_lane, "typescript-program-workspace-configuration"
        )["applies_to"]["exact_roots"] = ["code/programs/brain/ircd"]
        mutations.append(
            (
                "unknown-consumer-lane",
                unknown_consumer_lane,
                "REPOSITORY_SOURCE_SCOPE_INVALID",
            )
        )
        overlapping_authority = copy.deepcopy(canonical)
        exact_roots = boundary_by_id(
            overlapping_authority, "rust-root-workspace-manifest-cross-consumers"
        )["applies_to"]["exact_roots"]
        exact_roots.append("code/packages/rust/commonmark")
        exact_roots.sort(key=lambda path: path.encode("utf-8"))
        mutations.append(
            (
                "overlapping-authority",
                overlapping_authority,
                "REPOSITORY_SOURCE_SCOPE_COLLISION",
            )
        )
        sensitive_path = copy.deepcopy(canonical)
        boundary_by_id(sensitive_path, "haskell-workspace-project")["inputs"][0][
            "path"
        ] = "code/packages/haskell/.env"
        mutations.append(
            (
                "sensitive-workspace-input",
                sensitive_path,
                "REPOSITORY_SOURCE_SENSITIVE_PATH",
            )
        )

        for name, boundary, expected_code in mutations:
            with (
                self.subTest(name=name),
                self.assertRaises(runner.ConformanceError) as raised,
            ):
                runner._validate_repository_source_input_boundary(
                    boundary,
                    schema,
                    source_registry,
                )
            self.assertEqual(raised.exception.code, expected_code)

        with (
            mock.patch.object(
                runner,
                "MAX_REPOSITORY_SOURCE_SCOPES",
                canonical_summary["scope_count"] - 1,
            ),
            self.assertRaises(runner.ConformanceError) as raised,
        ):
            runner._validate_repository_source_input_boundary(
                canonical,
                schema,
                source_registry,
            )
        self.assertEqual(raised.exception.code, "REPOSITORY_SOURCE_SCOPE_LIMIT")

        with (
            mock.patch.object(
                runner,
                "MAX_REPOSITORY_SOURCE_AUTHORIZATIONS",
                canonical_summary["authorization_count"] - 1,
            ),
            self.assertRaises(runner.ConformanceError) as raised,
        ):
            runner._validate_repository_source_input_boundary(
                canonical,
                schema,
                source_registry,
            )
        self.assertEqual(
            raised.exception.code,
            "REPOSITORY_SOURCE_AUTHORIZATION_LIMIT",
        )

        for path in (
            "code/packages/typescript/.env.local",
            "code/packages/typescript/tsconfig.local.json",
            "code/packages/rust/.cargo/config.local.toml",
        ):
            with self.subTest(sensitive_path=path):
                self.assertTrue(runner._repository_source_sensitive_path(path))
        self.assertFalse(
            runner._repository_source_sensitive_path(
                "code/packages/rust/.cargo/config.toml"
            )
        )

    def test_repository_source_boundary_digest_frames_every_authoritative_field(
        self,
    ) -> None:
        canonical = runner.load_document(
            FIXTURE_ROOT / "repository-source-input-boundary.json"
        )
        canonical_digest = runner.repository_source_input_boundary_digest(canonical)
        reordered_keys = {
            key: canonical[key] for key in reversed(tuple(canonical.keys()))
        }
        self.assertEqual(
            runner.repository_source_input_boundary_digest(reordered_keys),
            canonical_digest,
        )

        def change_input_role(value) -> None:
            item = next(
                item for entry in value["boundaries"] for item in entry["inputs"]
            )
            previous = item["role"]
            item["role"] = (
                "shared_ancestor"
                if previous == "cross_package_exact"
                else "cross_package_exact"
            )
            self.assertNotEqual(item["role"], previous)

        mutations = []
        for name, mutate in (
            ("schema-version", lambda value: value.__setitem__("schema_version", 2)),
            (
                "registry-digest",
                lambda value: value.__setitem__(
                    "language_source_input_registry_sha256", "0" * 64
                ),
            ),
            (
                "boundary-id",
                lambda value: value["boundaries"][0].__setitem__(
                    "id", "haskell-workspace-project-v2"
                ),
            ),
            (
                "input-origin",
                lambda value: value["boundaries"][0].__setitem__(
                    "input_origin", "python"
                ),
            ),
            (
                "exact-root",
                lambda value: value["boundaries"][0]["applies_to"][
                    "exact_roots"
                ].__setitem__(0, "code/packages/haskell/arithmetic-v2"),
            ),
            (
                "input-path",
                lambda value: value["boundaries"][0]["inputs"][0].__setitem__(
                    "path", "code/packages/haskell/cabal-v2.project"
                ),
            ),
            ("input-role", change_input_role),
            (
                "generated-component",
                lambda value: next(
                    entry
                    for entry in value["boundaries"]
                    if entry["id"] == "rust-cargo-target-configuration"
                )["inputs"][0].__setitem__("generated_component", "vendor"),
            ),
            (
                "owner",
                lambda value: value["boundaries"][0].__setitem__("owner", "other"),
            ),
            (
                "reason",
                lambda value: value["boundaries"][0].__setitem__(
                    "reason", "Different reviewed reason."
                ),
            ),
        ):
            changed = copy.deepcopy(canonical)
            mutate(changed)
            mutations.append((name, changed))

        for name, changed in mutations:
            with self.subTest(name=name):
                self.assertNotEqual(changed, canonical)
                self.assertNotEqual(
                    runner.repository_source_input_boundary_digest(changed),
                    canonical_digest,
                )

    def test_repository_source_boundary_maximum_input_shape_is_linear(self) -> None:
        source_registry = runner.load_document(
            FIXTURE_ROOT / "language-source-input-registry.json"
        )
        schema = runner.load_document(
            FIXTURE_ROOT / "repository-source-input-boundary.schema.json"
        )
        boundary = {
            "schema_version": 1,
            "language_source_input_registry_sha256": runner.source_input_registry_digest(
                source_registry
            ),
            "boundaries": [
                {
                    "id": f"bulk-{boundary_index:03d}",
                    "input_origin": "rust",
                    "applies_to": {
                        "exact_roots": [
                            f"code/packages/go/bulk-consumer-{boundary_index:03d}"
                        ],
                        "descendant_roots": [],
                        "excluded_roots": [],
                    },
                    "inputs": [
                        {
                            "path": (
                                "code/packages/rust/bulk/"
                                f"{boundary_index:03d}/input-{input_index:03d}.toml"
                            ),
                            "role": "cross_package_exact",
                        }
                        for input_index in range(64)
                    ],
                    "reason": "Maximum-shape linear prefix-collision regression.",
                    "owner": "build-tool-shared-and-generated-boundary-source-input-contract",
                }
                for boundary_index in range(256)
            ],
        }
        self.assertEqual(
            runner._validate_repository_source_input_boundary(
                boundary,
                schema,
                source_registry,
            ),
            {
                "boundary_count": 256,
                "input_count": 16384,
                "scope_count": 256,
                "authorization_count": 16384,
            },
        )

    def test_language_source_input_registry_covers_reviewed_repository_inputs(
        self,
    ) -> None:
        registry = runner.load_document(
            FIXTURE_ROOT / "language-source-input-registry.json"
        )
        registry_sha256 = runner.source_input_registry_digest(registry)
        samples = [
            ("c", "code/packages/c/aes/tools/run.sh", "tools/run.sh"),
            ("cpp", "code/packages/cpp/aes/tools/run.ps1", "tools/run.ps1"),
            (
                "csharp",
                "code/packages/csharp/sql-csv-source/tests/CodingAdventures.SqlCsvSource.Tests/fixtures/departments.csv",
                "tests/CodingAdventures.SqlCsvSource.Tests/fixtures/departments.csv",
            ),
            (
                "dart",
                "code/packages/dart/wasm-runtime/test/fixtures/square_nostd.wasm",
                "test/fixtures/square_nostd.wasm",
            ),
            (
                "elixir",
                "code/packages/elixir/commonmark_parser/test/fixtures/spec.json",
                "test/fixtures/spec.json",
            ),
            (
                "fsharp",
                "code/packages/fsharp/sql-csv-source/tests/CodingAdventures.SqlCsvSource.Tests/fixtures/departments.csv",
                "tests/CodingAdventures.SqlCsvSource.Tests/fixtures/departments.csv",
            ),
            (
                "go",
                "code/packages/go/sql-csv-source/testdata/departments.csv",
                "testdata/departments.csv",
            ),
            (
                "go",
                "code/programs/go/mosaicbook-server/static/index.html",
                "static/index.html",
            ),
            (
                "haskell",
                "code/programs/haskell/conduit-hello/tools/run-tests.sh",
                "tools/run-tests.sh",
            ),
            (
                "lua",
                "code/packages/lua/commonmark/tests/commonmark_spec.json",
                "tests/commonmark_spec.json",
            ),
            (
                "mosaic",
                "code/programs/mosaic/venture-browser/scripts/build-all.sh",
                "scripts/build-all.sh",
            ),
            (
                "perl",
                "code/packages/perl/sql-csv-source/t/fixtures/departments.csv",
                "t/fixtures/departments.csv",
            ),
            (
                "python",
                "code/programs/python/unix-tools/basename.json",
                "basename.json",
            ),
            (
                "ruby",
                "code/packages/ruby/commonmark_parser/test/spec.json",
                "test/spec.json",
            ),
            (
                "ruby",
                "code/programs/ruby/build-tool/test/fixtures/simple/code/packages/ruby/pkg-a/src/main.py",
                "test/fixtures/simple/code/packages/ruby/pkg-a/src/main.py",
            ),
            (
                "ruby",
                "code/programs/ruby/build-tool/test/fixtures/simple/code/packages/ruby/pkg-a/pyproject.toml",
                "test/fixtures/simple/code/packages/ruby/pkg-a/pyproject.toml",
            ),
            (
                "rust",
                "code/packages/rust/wasm-conformance/tests/fixtures/testsuite/address.wast",
                "tests/fixtures/testsuite/address.wast",
            ),
            (
                "rust",
                "code/packages/rust/chief-of-staff-agent-stdio-host/tests/fixtures/echo_agent.py",
                "tests/fixtures/echo_agent.py",
            ),
            (
                "rust",
                "code/packages/rust/engram-wasm/js/engram-mosaic-host-wasm.mjs",
                "js/engram-mosaic-host-wasm.mjs",
            ),
            (
                "rust",
                "code/packages/rust/engram-wasm/js/smoke.mjs",
                "js/smoke.mjs",
            ),
            (
                "swift",
                "code/packages/swift/grammar-tools/regen-embedded-grammars.sh",
                "regen-embedded-grammars.sh",
            ),
            (
                "typescript",
                "code/packages/typescript/conduit/tsconfig.test.json",
                "tsconfig.test.json",
            ),
            (
                "typescript",
                "code/packages/typescript/grammar-tools/program/grammar-tools.cli.json",
                "program/grammar-tools.cli.json",
            ),
            (
                "typescript",
                "code/programs/typescript/engram-electron/electron/tsconfig.json",
                "electron/tsconfig.json",
            ),
        ]
        expected_digest = hashlib.sha256(b"reviewed-input").hexdigest()
        for language, repository_path, package_path in samples:
            with self.subTest(language=language, path=repository_path):
                self.assertTrue((runner.REPO_ROOT / repository_path).is_file())
                package_root = repository_path[: -(len(package_path) + 1)]
                actual = runner._expected_source_collection(
                    {
                        "language": language,
                        "package_root": package_root,
                        "mode": "extension",
                        "registry_sha256": registry_sha256,
                        "declared_srcs": [],
                        "candidates": [
                            {
                                "path": package_path,
                                "kind": "file",
                                "content_hex": b"reviewed-input".hex(),
                            }
                        ],
                    },
                    registry,
                )
                self.assertEqual(
                    actual,
                    [{"path": package_path, "digest": expected_digest}],
                )

        expected_site_inputs = {
            "code/sites/blog": sorted(
                [
                    f"data/{name}"
                    for name in os.listdir(SCRIPTS_DIR.parents[1] / "code/sites/blog/data")
                    if re.fullmatch(r"\.?\d{4}-\d{2}-\d{2}-.+\.md(\.id\.json)?", name)
                ]
                + [
                    "data/assets/.forme-pipeline.svg.id.json",
                    "data/assets/.pipeline-steps.js.id.json",
                    "data/assets/forme-pipeline.svg",
                ]
            ),
            "code/sites/landing-page": [
                "data/.index.landing.id.json",
                "data/assets/.og.jpg.id.json",
                "data/assets/og.jpg",
                "data/index.landing",
                "landing.css",
            ],
            # The products site is data-driven: every tracked `data/*.product`
            # file and its identity sidecar, every prose page under
            # `data/pages/` (/factory/, /factory/lessons/, /factory/playbook/,
            # /about/), the wayback collection (`data/wayback.collection`,
            # /products/wayback/), and the stylesheet.
            "code/sites/products": sorted(
                ["products.css", "data/wayback.collection"]
                + [
                    path
                    for name in os.listdir(
                        runner.REPO_ROOT / "code/sites/products/data"
                    )
                    if name.endswith(".product")
                    for path in (f"data/{name}", f"data/.{name}.id.json")
                ]
                + [
                    f"data/pages/{name}"
                    for name in os.listdir(
                        runner.REPO_ROOT / "code/sites/products/data/pages"
                    )
                    if name.endswith(".page")
                ]
            ),
        }
        typescript = next(
            entry
            for entry in registry["languages"]
            if entry["language"] == "typescript"
        )
        actual_site_inputs = {
            rule["package_root"]: rule["paths"]
            for rule in typescript["package_exact_inputs"]
            if rule["package_root"].startswith("code/sites/")
        }
        self.assertEqual(actual_site_inputs, expected_site_inputs)

        def tracked_blob(repository_path: str) -> bytes:
            stage_record = subprocess.check_output(
                ["git", "ls-files", "--stage", "-z", "--", repository_path],
                cwd=runner.REPO_ROOT,
            )
            entries = [entry for entry in stage_record.split(b"\0") if entry]
            self.assertEqual(len(entries), 1)
            metadata, staged_path = entries[0].split(b"\t", 1)
            mode, object_id, stage = metadata.decode("ascii").split()
            self.assertEqual(mode, "100644")
            self.assertEqual(stage, "0")
            self.assertEqual(staged_path.decode("utf-8"), repository_path)
            return subprocess.check_output(
                ["git", "cat-file", "blob", object_id],
                cwd=runner.REPO_ROOT,
            )

        for package_root, relative_paths in expected_site_inputs.items():
            for relative_path in relative_paths:
                repository_path = f"{package_root}/{relative_path}"
                with self.subTest(site_input=repository_path):
                    self.assertEqual(
                        (runner.REPO_ROOT / repository_path).read_bytes(),
                        tracked_blob(repository_path),
                    )

    def test_engram_wasm_registry_projects_exact_tracked_bytes(self) -> None:
        registry = runner.load_document(
            FIXTURE_ROOT / "language-source-input-registry.json"
        )
        registry_sha256 = runner.source_input_registry_digest(registry)
        package_root = "code/packages/rust/engram-wasm"
        package_paths = [
            "js/engram-mosaic-host-wasm.mjs",
            "js/smoke.mjs",
        ]

        def tracked_blob(repository_path: str) -> bytes:
            stage_record = subprocess.check_output(
                ["git", "ls-files", "--stage", "-z", "--", repository_path],
                cwd=runner.REPO_ROOT,
            )
            entries = [entry for entry in stage_record.split(b"\0") if entry]
            self.assertEqual(len(entries), 1)
            metadata, staged_path = entries[0].split(b"\t", 1)
            mode, object_id, stage = metadata.decode("ascii").split()
            self.assertEqual(mode, "100644")
            self.assertEqual(stage, "0")
            self.assertEqual(staged_path.decode("utf-8"), repository_path)
            return subprocess.check_output(
                ["git", "cat-file", "blob", object_id],
                cwd=runner.REPO_ROOT,
            )

        candidates = []
        expected = []
        tracked_bodies: dict[str, bytes] = {}
        for package_path in package_paths:
            repository_path = f"{package_root}/{package_path}"
            body = tracked_blob(repository_path)
            tracked_bodies[package_path] = body
            candidates.append(
                {"path": package_path, "kind": "file", "content_hex": body.hex()}
            )
            expected.append(
                {"path": package_path, "digest": hashlib.sha256(body).hexdigest()}
            )

        self.assertEqual(
            runner._expected_source_collection(
                {
                    "language": "rust",
                    "package_root": package_root,
                    "mode": "extension",
                    "registry_sha256": registry_sha256,
                    "declared_srcs": [],
                    "candidates": candidates,
                },
                registry,
            ),
            expected,
        )
        build_text = tracked_blob(f"{package_root}/BUILD").decode("utf-8")
        smoke_text = tracked_bodies["js/smoke.mjs"].decode("utf-8")
        self.assertIn("node js/smoke.mjs", build_text.splitlines())
        self.assertIn(
            'from "./engram-mosaic-host-wasm.mjs"',
            smoke_text,
        )
        self.assertIn(
            'readFileSync(join(here, "..", "pkg", "engram_engine.wasm"))',
            smoke_text,
        )

    def test_language_source_input_registry_rejects_drift_and_collisions(self) -> None:
        schema = runner.load_document(
            FIXTURE_ROOT / "language-source-input-registry.schema.json"
        )
        canonical = runner.load_document(
            FIXTURE_ROOT / "language-source-input-registry.json"
        )

        mutations: list[tuple[str, object, str]] = []

        missing = copy.deepcopy(canonical)
        missing["languages"].pop()
        mutations.append(
            ("missing-language", missing, "SOURCE_INPUT_REGISTRY_SCHEMA_INVALID")
        )

        duplicate = copy.deepcopy(canonical)
        duplicate["languages"].insert(1, copy.deepcopy(duplicate["languages"][0]))
        mutations.append(
            ("duplicate-language", duplicate, "SOURCE_INPUT_LANGUAGE_DUPLICATE")
        )

        unsorted = copy.deepcopy(canonical)
        unsorted["languages"][0], unsorted["languages"][1] = (
            unsorted["languages"][1],
            unsorted["languages"][0],
        )
        mutations.append(("unsorted-language", unsorted, "SOURCE_INPUT_NOT_CANONICAL"))

        collision = copy.deepcopy(canonical)
        collision["languages"][0]["root_exact_basenames"].append(
            collision["languages"][0]["recursive_exact_basenames"][0]
        )
        collision["languages"][0]["root_exact_basenames"].sort(
            key=lambda value: value.encode("utf-8")
        )
        mutations.append(("cross-role", collision, "SOURCE_INPUT_SELECTOR_COLLISION"))

        undeclared_alias = copy.deepcopy(canonical)
        undeclared_alias["languages"][2]["root_exact_basenames"].append("NUGET.CONFIG")
        undeclared_alias["languages"][2]["root_exact_basenames"].sort(
            key=lambda value: value.encode("utf-8")
        )
        mutations.append(
            (
                "undeclared-case-alias",
                undeclared_alias,
                "SOURCE_INPUT_SELECTOR_COLLISION",
            )
        )

        unsafe = copy.deepcopy(canonical)
        unsafe["languages"][0]["root_exact_relative_paths"].append("../escape")
        mutations.append(
            ("unsafe-path", unsafe, "SOURCE_INPUT_REGISTRY_SCHEMA_INVALID")
        )

        bidi = copy.deepcopy(canonical)
        bidi["languages"][0]["root_exact_basenames"].append("safe\u202efile")
        mutations.append(("bidi-control", bidi, "SOURCE_INPUT_PATH_UNSAFE"))

        generated_scope = copy.deepcopy(canonical)
        generated_scope["languages"][3]["scoped_inputs"][0]["path_prefix"] = "build"
        mutations.append(
            ("generated-scope", generated_scope, "SOURCE_INPUT_PATH_UNSAFE")
        )

        package_language = copy.deepcopy(canonical)
        rust_entry = next(
            entry for entry in package_language["languages"]
            if entry["language"] == "rust"
        )
        rust_entry["package_exact_inputs"][0]["package_root"] = (
            "code/packages/typescript/engram-wasm"
        )
        mutations.append(
            (
                "package-root-language-mismatch",
                package_language,
                "SOURCE_INPUT_PACKAGE_ROOT_LANGUAGE_MISMATCH",
            )
        )

        duplicate_package_id = copy.deepcopy(canonical)
        rust_entry = next(
            entry for entry in duplicate_package_id["languages"]
            if entry["language"] == "rust"
        )
        rust_entry["package_exact_inputs"].append(
            copy.deepcopy(rust_entry["package_exact_inputs"][0])
        )
        mutations.append(
            (
                "duplicate-package-id",
                duplicate_package_id,
                "SOURCE_INPUT_NOT_CANONICAL",
            )
        )

        unsafe_package_root = copy.deepcopy(canonical)
        rust_entry = next(
            entry for entry in unsafe_package_root["languages"]
            if entry["language"] == "rust"
        )
        rust_entry["package_exact_inputs"][0]["package_root"] = (
            "code/packages/rust/engram-wasm."
        )
        mutations.append(
            (
                "unsafe-package-root",
                unsafe_package_root,
                "SOURCE_INPUT_PATH_UNSAFE",
            )
        )

        duplicate_package_root = copy.deepcopy(canonical)
        rust_entry = next(
            entry for entry in duplicate_package_root["languages"]
            if entry["language"] == "rust"
        )
        second_rule = copy.deepcopy(rust_entry["package_exact_inputs"][0])
        second_rule["id"] = "rust-engram-wasm-second-inputs"
        rust_entry["package_exact_inputs"].append(second_rule)
        rust_entry["package_exact_inputs"].sort(
            key=lambda item: item["id"].encode("utf-8")
        )
        mutations.append(
            (
                "duplicate-package-root",
                duplicate_package_root,
                "SOURCE_INPUT_SELECTOR_COLLISION",
            )
        )

        unsorted_package_paths = copy.deepcopy(canonical)
        rust_entry = next(
            entry for entry in unsorted_package_paths["languages"]
            if entry["language"] == "rust"
        )
        rust_entry["package_exact_inputs"][0]["paths"].reverse()
        mutations.append(
            (
                "unsorted-package-paths",
                unsorted_package_paths,
                "SOURCE_INPUT_NOT_CANONICAL",
            )
        )

        unsafe_package_path = copy.deepcopy(canonical)
        rust_entry = next(
            entry for entry in unsafe_package_path["languages"]
            if entry["language"] == "rust"
        )
        rust_entry["package_exact_inputs"][0]["paths"].append("js/smoke.mjs.")
        rust_entry["package_exact_inputs"][0]["paths"].sort(
            key=lambda value: value.encode("utf-8")
        )
        mutations.append(
            (
                "unsafe-package-path",
                unsafe_package_path,
                "SOURCE_INPUT_PATH_UNSAFE",
            )
        )

        generated_package_path = copy.deepcopy(canonical)
        rust_entry = next(
            entry for entry in generated_package_path["languages"]
            if entry["language"] == "rust"
        )
        rust_entry["package_exact_inputs"][0]["paths"].append(
            ".build/generated.wasm"
        )
        rust_entry["package_exact_inputs"][0]["paths"].sort(
            key=lambda value: value.encode("utf-8")
        )
        mutations.append(
            (
                "generated-package-path",
                generated_package_path,
                "SOURCE_INPUT_PATH_UNSAFE",
            )
        )

        package_prefix_collision = copy.deepcopy(canonical)
        rust_entry = next(
            entry for entry in package_prefix_collision["languages"]
            if entry["language"] == "rust"
        )
        rust_entry["package_exact_inputs"][0]["paths"] = ["a", "a/b"]
        mutations.append(
            (
                "package-prefix-collision",
                package_prefix_collision,
                "SOURCE_INPUT_SELECTOR_COLLISION",
            )
        )

        package_global_prefix_collision = copy.deepcopy(canonical)
        rust_entry = next(
            entry for entry in package_global_prefix_collision["languages"]
            if entry["language"] == "rust"
        )
        rust_entry["root_exact_relative_paths"].append("js")
        rust_entry["root_exact_relative_paths"].sort(
            key=lambda value: value.encode("utf-8")
        )
        mutations.append(
            (
                "package-global-prefix-collision",
                package_global_prefix_collision,
                "SOURCE_INPUT_SELECTOR_COLLISION",
            )
        )

        for index, sensitive_package_path in enumerate(
            (
                ".env",
                "credentials.json",
                "local.properties",
                "secrets/data.json",
                "signing.key",
                "token.txt",
            )
        ):
            sensitive_package_input = copy.deepcopy(canonical)
            rust_entry = next(
                entry for entry in sensitive_package_input["languages"]
                if entry["language"] == "rust"
            )
            rust_entry["package_exact_inputs"][0]["paths"] = [
                sensitive_package_path
            ]
            mutations.append(
                (
                    f"sensitive-package-path-{index}",
                    sensitive_package_input,
                    "SOURCE_INPUT_SENSITIVE_PATH",
                )
            )

        for index, sensitive_root_component in enumerate(
            (".env", "credentials", "local", "secrets", "signing", "token")
        ):
            sensitive_package_root = copy.deepcopy(canonical)
            rust_entry = next(
                entry for entry in sensitive_package_root["languages"]
                if entry["language"] == "rust"
            )
            rust_entry["package_exact_inputs"][0]["package_root"] = (
                f"code/packages/rust/{sensitive_root_component}"
            )
            rust_entry["package_exact_inputs"][0]["paths"] = ["README.md"]
            mutations.append(
                (
                    f"sensitive-package-root-{index}",
                    sensitive_package_root,
                    "SOURCE_INPUT_SENSITIVE_PATH",
                )
            )

        package_global_collision = copy.deepcopy(canonical)
        rust_entry = next(
            entry for entry in package_global_collision["languages"]
            if entry["language"] == "rust"
        )
        rust_entry["root_exact_relative_paths"].append("js/smoke.mjs")
        rust_entry["root_exact_relative_paths"].sort(
            key=lambda value: value.encode("utf-8")
        )
        mutations.append(
            (
                "package-global-collision",
                package_global_collision,
                "SOURCE_INPUT_SELECTOR_COLLISION",
            )
        )

        package_global_casefold_collision = copy.deepcopy(canonical)
        rust_entry = next(
            entry for entry in package_global_casefold_collision["languages"]
            if entry["language"] == "rust"
        )
        rust_entry["root_exact_relative_paths"].append("js/Smoke.mjs")
        rust_entry["root_exact_relative_paths"].sort(
            key=lambda value: value.encode("utf-8")
        )
        mutations.append(
            (
                "package-global-casefold-collision",
                package_global_casefold_collision,
                "SOURCE_INPUT_SELECTOR_COLLISION",
            )
        )

        package_casefold_collision = copy.deepcopy(canonical)
        rust_entry = next(
            entry for entry in package_casefold_collision["languages"]
            if entry["language"] == "rust"
        )
        rust_entry["package_exact_inputs"][0]["paths"].append("js/Smoke.mjs")
        rust_entry["package_exact_inputs"][0]["paths"].sort(
            key=lambda value: value.encode("utf-8")
        )
        mutations.append(
            (
                "package-casefold-collision",
                package_casefold_collision,
                "SOURCE_INPUT_SELECTOR_COLLISION",
            )
        )

        scoped_collision = copy.deepcopy(canonical)
        overlapping = copy.deepcopy(
            scoped_collision["languages"][3]["scoped_inputs"][0]
        )
        overlapping["id"] = "dart-flutter-android-overlap"
        overlapping["suffixes"] = [".kt"]
        scoped_collision["languages"][3]["scoped_inputs"].append(overlapping)
        scoped_collision["languages"][3]["scoped_inputs"].sort(
            key=lambda item: item["id"].encode("utf-8")
        )
        mutations.append(
            (
                "scoped-collision",
                scoped_collision,
                "SOURCE_INPUT_SELECTOR_COLLISION",
            )
        )

        scoped_global_suffix = copy.deepcopy(canonical)
        scoped_global_suffix["languages"][0]["scoped_inputs"].append(
            {
                "id": "c-global-suffix-overlap",
                "role": "native_companion",
                "decision": "include",
                "scope": "subtree",
                "path_prefix": "native",
                "suffixes": [".c"],
                "exact_basenames": [],
                "reason": "negative collision fixture",
                "owner": "build-tool-language-source-input-registry-corpus-and-engine-audit",
            }
        )
        scoped_global_suffix["languages"][0]["scoped_inputs"].sort(
            key=lambda item: item["id"].encode("utf-8")
        )
        mutations.append(
            (
                "scoped-global-suffix",
                scoped_global_suffix,
                "SOURCE_INPUT_SELECTOR_COLLISION",
            )
        )

        scoped_global_basename = copy.deepcopy(canonical)
        scoped_global_basename["languages"][0]["scoped_inputs"].append(
            {
                "id": "c-global-basename-overlap",
                "role": "native_companion",
                "decision": "include",
                "scope": "subtree",
                "path_prefix": "native",
                "suffixes": [],
                "exact_basenames": ["CMakeLists.txt"],
                "reason": "negative collision fixture",
                "owner": "build-tool-language-source-input-registry-corpus-and-engine-audit",
            }
        )
        scoped_global_basename["languages"][0]["scoped_inputs"].sort(
            key=lambda item: item["id"].encode("utf-8")
        )
        mutations.append(
            (
                "scoped-global-basename",
                scoped_global_basename,
                "SOURCE_INPUT_SELECTOR_COLLISION",
            )
        )

        exact_path_suffix = copy.deepcopy(canonical)
        exact_path_suffix["languages"][3]["root_exact_relative_paths"].append(
            "main.dart"
        )
        exact_path_suffix["languages"][3]["root_exact_relative_paths"].sort(
            key=lambda value: value.encode("utf-8")
        )
        mutations.append(
            (
                "exact-path-suffix-overlap",
                exact_path_suffix,
                "SOURCE_INPUT_SELECTOR_COLLISION",
            )
        )

        recursive_basename_suffix = copy.deepcopy(canonical)
        recursive_basename_suffix["languages"][3]["recursive_exact_basenames"] = [
            "main.dart"
        ]
        mutations.append(
            (
                "recursive-basename-suffix-overlap",
                recursive_basename_suffix,
                "SOURCE_INPUT_SELECTOR_COLLISION",
            )
        )

        selector_budget = copy.deepcopy(canonical)
        selector_budget["languages"][0]["scoped_inputs"] = [
            {
                "id": f"c-budget-{group:02d}",
                "role": "native_companion",
                "decision": "include",
                "scope": "subtree",
                "path_prefix": f"budget-{group:02d}",
                "suffixes": [
                    f".budget-{group:02d}-{index:03d}" for index in range(256)
                ],
                "exact_basenames": [],
                "reason": "negative aggregate selector-budget fixture",
                "owner": "build-tool-language-source-input-registry-corpus-and-engine-audit",
            }
            for group in range(17)
        ]
        mutations.append(
            (
                "aggregate-selector-budget",
                selector_budget,
                "SOURCE_INPUT_SELECTOR_LIMIT",
            )
        )

        excluded_scope = copy.deepcopy(canonical)
        excluded_scope["languages"][3]["scoped_inputs"][0]["decision"] = "exclude"
        mutations.append(
            (
                "excluded-scope",
                excluded_scope,
                "SOURCE_INPUT_REGISTRY_SCHEMA_INVALID",
            )
        )

        malformed_selector_type = copy.deepcopy(canonical)
        malformed_selector_type["languages"][0]["recursive_suffixes"] = 7
        mutations.append(
            (
                "malformed-selector-type",
                malformed_selector_type,
                "SOURCE_INPUT_REGISTRY_SCHEMA_INVALID",
            )
        )

        missing_owner = copy.deepcopy(canonical)
        missing_owner["languages"][3]["scoped_inputs"][0]["owner"] = ""
        mutations.append(
            (
                "missing-owner",
                missing_owner,
                "SOURCE_INPUT_REGISTRY_SCHEMA_INVALID",
            )
        )

        for name, registry, expected_code in mutations:
            with (
                self.subTest(name=name),
                self.assertRaises(runner.ConformanceError) as raised,
            ):
                runner._validate_source_input_registry(registry, schema)
            self.assertEqual(raised.exception.code, expected_code)

        allowed_near_names = copy.deepcopy(canonical)
        rust_entry = next(
            entry for entry in allowed_near_names["languages"]
            if entry["language"] == "rust"
        )
        rust_entry["package_exact_inputs"][0]["paths"] = sorted(
            [
                ".env-example",
                "credentials-guide.json",
                "localization.properties",
                "secretary-notes.txt",
                "signature-guide.md",
                "tokenizer.json",
            ],
            key=lambda value: value.encode("utf-8"),
        )
        self.assertEqual(
            runner._validate_source_input_registry(allowed_near_names, schema)[
                "language_count"
            ],
            23,
        )
        for allowed_root_component in (
            "credential-custody",
            "environment",
            "localization",
            "signature",
            "tokenizer",
        ):
            with self.subTest(allowed_root_component=allowed_root_component):
                allowed_root = copy.deepcopy(canonical)
                rust_entry = next(
                    entry for entry in allowed_root["languages"]
                    if entry["language"] == "rust"
                )
                rust_entry["package_exact_inputs"][0]["package_root"] = (
                    f"code/packages/rust/{allowed_root_component}"
                )
                rust_entry["package_exact_inputs"][0]["paths"] = ["README.md"]
                self.assertEqual(
                    runner._validate_source_input_registry(allowed_root, schema)[
                        "language_count"
                    ],
                    23,
                )

    def test_expected_results_are_checked_in_canonical_order(self) -> None:
        for case_path in sorted(CASES_ROOT.glob("*.json")):
            case = runner.load_document(case_path)
            self.assertEqual(
                case["expected"],
                runner.canonicalize_result(case["expected"]),
                case_path.name,
            )

    def test_every_process_free_domain_is_bootstrap_modeled(self) -> None:
        self.assertEqual(
            runner.BOOTSTRAP_DOMAINS,
            set(runner.DOMAIN_CAPABILITIES) - {"execution"},
        )

    def test_ci_gate_selection_oracle_closes_fail_open_and_negative_cases(self) -> None:
        expectations = {
            "ci-gate-selection-force.json": [True, True],
            "ci-gate-selection-null-affected.json": [True, True],
            "ci-gate-selection-null-changed-files.json": [True, True],
            "ci-gate-selection-machinery.json": [True, True],
            "ci-gate-selection-package-and-path.json": [True, True],
            "ci-gate-selection-recursive-glob.json": [False, True],
            "ci-gate-selection-unrelated.json": [False, False],
        }
        for filename, required in expectations.items():
            with self.subTest(filename=filename):
                case = load_case(filename)
                self.assertEqual(
                    [gate["required"] for gate in case["expected"]["result"]["gates"]],
                    required,
                )
                self.assertEqual(
                    runner.assert_result_matches(case, copy.deepcopy(case["expected"])),
                    case["expected"],
                )

    def test_ci_gate_selection_rejects_duplicate_ids_and_output_names(self) -> None:
        schema_args = {
            "case_schema": runner.load_document(FIXTURE_ROOT / "schema.json"),
            "result_schema": runner.load_document(FIXTURE_ROOT / "result.schema.json"),
            "plan_schema": runner.load_document(
                runner.REPO_ROOT / "code/specs/schemas/build-plan-v1.schema.json"
            ),
        }
        mutations = (
            ("alpha-job", "CASE_CI_GATE_DUPLICATE"),
            ("alpha_job", "CASE_CI_GATE_OUTPUT_COLLISION"),
        )
        for gate_id, code in mutations:
            with self.subTest(code=code):
                case = load_case("ci-gate-selection-unrelated.json")
                case["input"]["options"]["registry"]["gates"][1]["id"] = gate_id
                with self.assertRaises(runner.ConformanceError) as raised:
                    runner.validate_case_document(case, **schema_args)
                self.assertEqual(raised.exception.code, code)

    def test_malformed_capabilities_fail_schema_validation_not_routing(self) -> None:
        case = load_case("discovery-simple.json")
        case["capabilities"] = [{"execution": False}]
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(
                case,
                case_schema=runner.load_document(FIXTURE_ROOT / "schema.json"),
                result_schema=runner.load_document(FIXTURE_ROOT / "result.schema.json"),
                plan_schema=runner.load_document(
                    runner.REPO_ROOT / "code/specs/schemas/build-plan-v1.schema.json"
                ),
            )
        self.assertEqual(raised.exception.code, "CASE_SCHEMA_INVALID")

    def test_replace_existing_requires_write_capability(self) -> None:
        case = load_case("plan-replace-existing.json")
        case["capabilities"] = ["plan_v1_read"]
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(
                case,
                case_schema=runner.load_document(FIXTURE_ROOT / "schema.json"),
                result_schema=runner.load_document(FIXTURE_ROOT / "result.schema.json"),
                plan_schema=runner.load_document(
                    runner.REPO_ROOT / "code/specs/schemas/build-plan-v1.schema.json"
                ),
            )
        self.assertEqual(raised.exception.code, "CASE_CAPABILITY_MISSING")

    def test_replace_existing_validates_both_input_plans(self) -> None:
        schema_args = {
            "case_schema": runner.load_document(FIXTURE_ROOT / "schema.json"),
            "result_schema": runner.load_document(FIXTURE_ROOT / "result.schema.json"),
            "plan_schema": runner.load_document(
                runner.REPO_ROOT / "code/specs/schemas/build-plan-v1.schema.json"
            ),
        }
        for key, code in (
            ("existing_plan", "CASE_EXISTING_PLAN_SCHEMA_INVALID"),
            ("plan", "CASE_PLAN_SCHEMA_INVALID"),
        ):
            with self.subTest(key=key):
                case = load_case("plan-replace-existing.json")
                case["input"]["options"][key] = {}
                with self.assertRaises(runner.ConformanceError) as raised:
                    runner.validate_case_document(case, **schema_args)
                self.assertEqual(raised.exception.code, code)


class ExecutionDenialTests(unittest.TestCase):
    def assert_denied_before_side_effects(self, case: dict[str, object]) -> None:
        with (
            mock.patch.object(tempfile, "TemporaryDirectory") as temporary,
            mock.patch.object(runner.base64, "b64decode") as decode,
            mock.patch.object(os, "chmod") as chmod,
            mock.patch.object(subprocess, "run") as process,
            self.assertRaises(runner.ConformanceError) as raised,
        ):
            runner.preflight_workspace(case)

        self.assertEqual(raised.exception.code, "EXECUTION_DISABLED")
        temporary.assert_not_called()
        decode.assert_not_called()
        chmod.assert_not_called()
        process.assert_not_called()

    def test_execution_intent_is_denied_in_every_routing_field(self) -> None:
        base = load_case("discovery-windows-override.json")

        domain = copy.deepcopy(base)
        domain["domain"] = "execution"
        self.assert_denied_before_side_effects(domain)

        operation = copy.deepcopy(base)
        operation["input"]["operation"] = "execution"
        self.assert_denied_before_side_effects(operation)

        execution_capability = copy.deepcopy(base)
        execution_capability["capabilities"].append("execution")
        self.assert_denied_before_side_effects(execution_capability)

        trusted_capability = copy.deepcopy(base)
        trusted_capability["capabilities"].append("trusted_execution")
        self.assert_denied_before_side_effects(trusted_capability)

    def test_validate_result_rejects_execution_before_reading_the_result(
        self,
    ) -> None:
        case = load_case("discovery-windows-override.json")
        case["domain"] = "execution"
        with tempfile.TemporaryDirectory() as directory:
            case_path = Path(directory) / "case.json"
            case_path.write_text(json.dumps(case), encoding="utf-8")
            missing_result = Path(directory) / "missing-result.json"
            with self.assertRaises(runner.ConformanceError) as raised:
                runner.validate_result_files(case_path, missing_result)
        self.assertEqual(raised.exception.code, "EXECUTION_DISABLED")

    def test_cli_execution_intent_is_denied_before_workspace_decoding(
        self,
    ) -> None:
        case = load_case("cli-dry-run-success.json")
        case["input"]["options"]["requires_execution"] = True
        case["workspace"]["files"] = [
            {
                "path": "fixtures/invalid.bin",
                "content_base64": "not base64!",
            }
        ]
        with (
            mock.patch.object(tempfile, "TemporaryDirectory") as temporary,
            mock.patch.object(runner.base64, "b64decode") as decode,
            mock.patch.object(subprocess, "run") as process,
            self.assertRaises(runner.ConformanceError) as raised,
        ):
            runner.preflight_workspace(case)
        self.assertEqual(raised.exception.code, "EXECUTION_DISABLED")
        temporary.assert_not_called()
        decode.assert_not_called()
        process.assert_not_called()


class WorkspacePreflightTests(unittest.TestCase):
    def test_decodes_exact_files_without_creating_a_workspace(self) -> None:
        case = load_case("discovery-simple.json")
        case["workspace"]["files"].append(
            {
                "path": "fixtures/space and & metacharacters.bin",
                "content_base64": "AAEC/w==",
            }
        )

        with mock.patch.object(
            tempfile,
            "TemporaryDirectory",
        ) as temporary:
            staged = {
                entry.path: entry.content for entry in runner.preflight_workspace(case)
            }

        temporary.assert_not_called()
        self.assertEqual(
            staged["code/packages/python/demo/BUILD"],
            b"python -m unittest discover tests\n",
        )
        self.assertEqual(
            staged["fixtures/space and & metacharacters.bin"],
            b"\x00\x01\x02\xff",
        )

    def test_invalid_base64_and_workspace_limit_fail_before_root_creation(self) -> None:
        invalid = load_case("discovery-simple.json")
        invalid["workspace"]["files"][0] = {
            "path": "code/packages/python/demo/BUILD",
            "content_base64": "AB==",
        }
        with (
            mock.patch.object(tempfile, "TemporaryDirectory") as temporary,
            self.assertRaises(runner.ConformanceError) as raised,
        ):
            runner.preflight_workspace(invalid)
        self.assertEqual(raised.exception.code, "WORKSPACE_BASE64_NONCANONICAL")
        temporary.assert_not_called()

        oversized = load_case("discovery-simple.json")
        oversized["limits"]["workspace_bytes"] = 1
        with (
            mock.patch.object(tempfile, "TemporaryDirectory") as temporary,
            self.assertRaises(runner.ConformanceError) as raised,
        ):
            runner.preflight_workspace(oversized)
        self.assertEqual(raised.exception.code, "WORKSPACE_BYTE_LIMIT")
        temporary.assert_not_called()

        malformed = load_case("discovery-simple.json")
        malformed["workspace"]["files"][0] = {
            "path": "code/packages/python/demo/BUILD",
            "content_base64": "not base64!",
        }
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.preflight_workspace(malformed)
        self.assertEqual(raised.exception.code, "WORKSPACE_BASE64_INVALID")

    def test_malformed_workspace_shapes_are_rejected(self) -> None:
        base = load_case("discovery-simple.json")
        for workspace, code in (
            ({}, "WORKSPACE_FILES_INVALID"),
            ({"files": ["not-an-object"]}, "WORKSPACE_FILE_INVALID"),
            (
                {"files": [{"path": "fixtures/no-content"}]},
                "WORKSPACE_CONTENT_MISSING",
            ),
        ):
            case = copy.deepcopy(base)
            case["workspace"] = workspace
            with self.subTest(code=code):
                with self.assertRaises(runner.ConformanceError) as raised:
                    runner.preflight_workspace(case)
                self.assertEqual(raised.exception.code, code)

    def test_path_aliases_collisions_and_prefix_conflicts_fail_preflight(self) -> None:
        base = load_case("discovery-simple.json")
        unsafe_paths = (
            "/absolute",
            "C:/drive",
            "//server/share",
            "../escape",
            "fixtures/CONIN$.txt",
            "fixtures/CONOUT$.txt",
            "fixtures/CLOCK$.txt",
        )
        for unsafe_path in unsafe_paths:
            case = copy.deepcopy(base)
            case["workspace"]["files"][0]["path"] = unsafe_path
            with self.subTest(path=unsafe_path):
                with (
                    mock.patch.object(
                        tempfile,
                        "TemporaryDirectory",
                    ) as temporary,
                    self.assertRaises(runner.ConformanceError) as raised,
                ):
                    runner.preflight_workspace(case)
                self.assertEqual(raised.exception.code, "WORKSPACE_PATH_UNSAFE")
                temporary.assert_not_called()

        collision = copy.deepcopy(base)
        collision["workspace"]["files"].append(
            {
                "path": "CODE/PACKAGES/PYTHON/DEMO/build",
                "content_utf8": "collision\n",
            }
        )
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.preflight_workspace(collision)
        self.assertEqual(raised.exception.code, "WORKSPACE_PATH_COLLISION")

        prefix = copy.deepcopy(base)
        prefix["workspace"]["files"] = [
            {"path": "fixtures/data", "content_utf8": "file\n"},
            {"path": "fixtures/data/child", "content_utf8": "child\n"},
        ]
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.preflight_workspace(prefix)
        self.assertEqual(raised.exception.code, "WORKSPACE_PATH_PREFIX_CONFLICT")


class ResultValidationTests(unittest.TestCase):
    def test_domain_result_schema_rejects_field_name_drift(self) -> None:
        discovery = load_case("discovery-simple.json")
        typo = copy.deepcopy(discovery["expected"])
        package = typo["result"]["packages"][0]
        package["buildfile"] = package.pop("build_file")
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.assert_result_matches(discovery, typo)
        self.assertEqual(raised.exception.code, "RESULT_SCHEMA_INVALID")

        toolchains = load_case("toolchain-detection-shared.json")
        incomplete = copy.deepcopy(toolchains["expected"])
        del incomplete["result"]["toolchains"]["ocaml"]
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.assert_result_matches(toolchains, incomplete)
        self.assertEqual(
            raised.exception.code,
            "RESULT_PURE_SCHEMA_INVALID",
        )

        graph = load_case("graph-diamond.json")
        extra = copy.deepcopy(graph["expected"])
        extra["result"]["unexpected"] = []
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.assert_result_matches(graph, extra)
        self.assertEqual(raised.exception.code, "RESULT_SCHEMA_INVALID")

    def test_graph_result_requires_canonical_edge_order(self) -> None:
        case = load_case("graph-diamond.json")
        noncanonical_edges = copy.deepcopy(case["expected"])
        noncanonical_edges["result"]["edges"].reverse()
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.assert_result_matches(case, noncanonical_edges)
        self.assertEqual(raised.exception.code, "RESULT_GRAPH_RESULT_INVALID")

        unordered_level = copy.deepcopy(case["expected"])
        unordered_level["result"]["levels"][1].reverse()
        canonical = runner.assert_result_matches(case, unordered_level)

        self.assertEqual(canonical, case["expected"])

    def test_result_mismatch_and_identity_mismatch_are_distinct(self) -> None:
        case = load_case("graph-diamond.json")
        mismatch = copy.deepcopy(case["expected"])
        mismatch["result"]["edges"][0] = [
            "python/pkg-a",
            "python/pkg-b",
        ]
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.assert_result_matches(case, mismatch)
        self.assertEqual(raised.exception.code, "RESULT_GRAPH_RESULT_INVALID")

        wrong_identity = copy.deepcopy(case["expected"])
        wrong_identity["case_id"] = "graph/not-this-case"
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.assert_result_matches(case, wrong_identity)
        self.assertEqual(raised.exception.code, "RESULT_CASE_ID_MISMATCH")

    def test_plan_semantics_reject_unknown_references_and_duplicate_names(
        self,
    ) -> None:
        case = load_case("plan-affected-empty.json")

        duplicate = copy.deepcopy(case["expected"])
        duplicate_package = copy.deepcopy(duplicate["result"]["plan"]["packages"][0])
        duplicate_package["build_commands"] = ["different"]
        duplicate["result"]["plan"]["packages"].append(duplicate_package)
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.assert_result_matches(case, duplicate)
        self.assertEqual(raised.exception.code, "RESULT_PLAN_PACKAGE_DUPLICATE")

        unknown_edge = copy.deepcopy(case["expected"])
        unknown_edge["result"]["plan"]["dependency_edges"] = [
            ["python/missing", "python/pkg-a"]
        ]
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.assert_result_matches(case, unknown_edge)
        self.assertEqual(raised.exception.code, "RESULT_PLAN_EDGE_UNKNOWN")

        unknown_affected = copy.deepcopy(case["expected"])
        unknown_affected["result"]["plan"]["affected_packages"] = ["python/missing"]
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.assert_result_matches(case, unknown_affected)
        self.assertEqual(raised.exception.code, "RESULT_PLAN_AFFECTED_UNKNOWN")

    def test_validate_result_uses_the_bounded_parser_for_result_bytes(self) -> None:
        case_path = CASES_ROOT / "graph-diamond.json"
        with tempfile.TemporaryDirectory() as directory:
            result_path = Path(directory) / "result.json"
            result_path.write_bytes(
                b'{"schema_version":1,"case_id":"graph/diamond",'
                b'"domain":"graph","outcome":"ok","result":'
                + (b"[" * 1100)
                + b"0"
                + (b"]" * 1100)
                + b',"diagnostics":[]}'
            )
            with self.assertRaises(runner.ConformanceError) as raised:
                runner.validate_result_files(case_path, result_path)
        self.assertEqual(raised.exception.code, "JSON_DEPTH_EXCEEDED")

    def test_validate_result_enforces_the_case_output_limit(self) -> None:
        case_path = CASES_ROOT / "graph-diamond.json"
        case = load_case(case_path.name)
        payload = json.dumps(case["expected"]).encode("utf-8")
        output_limit = case["limits"]["output_bytes"]
        oversized = (b" " * (output_limit + 1 - len(payload))) + payload
        with tempfile.TemporaryDirectory() as directory:
            result_path = Path(directory) / "result.json"
            result_path.write_bytes(oversized)
            with self.assertRaises(runner.ConformanceError) as raised:
                runner.validate_result_files(case_path, result_path)
        self.assertEqual(raised.exception.code, "JSON_INPUT_TOO_LARGE")


class PureDomainValidationTests(unittest.TestCase):
    def _schema_args(self) -> dict[str, object]:
        return {
            "case_schema": runner.load_document(FIXTURE_ROOT / "schema.json"),
            "result_schema": runner.load_document(FIXTURE_ROOT / "result.schema.json"),
            "plan_schema": runner.load_document(
                runner.REPO_ROOT / "code/specs/schemas/build-plan-v1.schema.json"
            ),
            "pure_domain_schema": runner.load_document(
                FIXTURE_ROOT / "pure-domains.schema.json"
            ),
        }

    def _result_schema_args(self) -> dict[str, object]:
        arguments = self._schema_args()
        arguments.pop("case_schema")
        return arguments

    def test_cli_parser_normalizes_defaults_and_typed_values(self) -> None:
        parsed, diagnostic = runner._parse_cli_argv(
            [
                "--root=code",
                "--language",
                "ocaml",
                "--jobs=256",
                "--force",
                "--no-validate-build-files",
                "--clippy",
                "--diff-base",
                "HEAD~1",
                "--cache-file=artifacts/cache.json",
                "--emit-plan",
                "artifacts/plan.json",
                "--shard-count=256",
                "--emit-shard-matrix",
            ]
        )
        self.assertIsNone(diagnostic)
        self.assertEqual(
            parsed,
            {
                "cache_file": "artifacts/cache.json",
                "clippy": True,
                "detect_languages": False,
                "diff_base": "HEAD~1",
                "dry_run": False,
                "emit_plan": "artifacts/plan.json",
                "emit_shard_matrix": True,
                "force": True,
                "jobs": 256,
                "language": "ocaml",
                "plan_file": None,
                "root": "code",
                "shard_count": 256,
                "shard_index": None,
                "validate_build_files": False,
            },
        )

        plan_parse, plan_diagnostic = runner._parse_cli_argv(
            [
                "--root",
                ".",
                "--plan-file=artifacts/plan.json",
                "--shard-index",
                "0",
                "--detect-languages",
                "--validate-build-files",
            ]
        )
        self.assertIsNone(plan_diagnostic)
        if plan_parse is None:
            self.fail("valid plan-consumption arguments did not produce a parse")
        self.assertEqual(plan_parse["root"], ".")
        self.assertEqual(plan_parse["plan_file"], "artifacts/plan.json")
        self.assertEqual(plan_parse["shard_index"], 0)
        self.assertTrue(plan_parse["detect_languages"])
        self.assertTrue(plan_parse["validate_build_files"])

    def test_cli_parser_rejects_reserved_and_inert_host_syntax(self) -> None:
        cases = {
            ("--workspace-root=repo",): "CLI_ARGUMENT_RESERVED",
            ("@args.txt",): "CLI_ARGUMENT_UNSAFE",
            ("TOKEN=value",): "CLI_ARGUMENT_UNSAFE",
            ("--root=$HOME",): "CLI_ARGUMENT_UNSAFE",
            ("--diff-base=$(whoami)",): "CLI_ARGUMENT_UNSAFE",
            ("--root=repo>outside",): "CLI_ARGUMENT_UNSAFE",
            ("--language=python;whoami",): "CLI_ARGUMENT_UNSAFE",
            ("--language=e\u0301",): "CLI_USAGE_INVALID",
            ("--root=repo\nx",): "CLI_ARGUMENT_UNSAFE",
            ("\ud800",): "CLI_ARGUMENT_UNSAFE",
            ("--emit-plan", "../outside.json"): "CLI_PATH_UNSAFE",
            ("--jobs=0",): "CLI_USAGE_INVALID",
            ("--jobs=01",): "CLI_USAGE_INVALID",
            ("--language=",): "CLI_USAGE_INVALID",
            ("--language=zig",): "CLI_USAGE_INVALID",
            ("--diff-base=../main",): "CLI_USAGE_INVALID",
            ("--diff-base=refs/foo.lock/bar",): "CLI_USAGE_INVALID",
            ("--diff-base=refs/.hidden/main",): "CLI_USAGE_INVALID",
            ("--diff-base=refs/main.",): "CLI_USAGE_INVALID",
            ("--dry-run", "--dry-run"): "CLI_USAGE_INVALID",
            ("--plan-file=plan.json", "--emit-plan=other.json"): "CLI_USAGE_INVALID",
            ("--shard-count=2",): "CLI_USAGE_INVALID",
            ("--shard-index=0",): "CLI_USAGE_INVALID",
            ("--emit-shard-matrix",): "CLI_USAGE_INVALID",
            tuple("--force" for _ in range(65)): "CLI_ARGUMENT_LIMIT",
            ("x" * 257,): "CLI_ARGUMENT_LIMIT",
            tuple("é" * 64 for _ in range(64)): "CLI_ARGUMENT_LIMIT",
        }
        for argv, expected in cases.items():
            with self.subTest(argv=argv):
                parsed, diagnostic = runner._parse_cli_argv(list(argv))
                self.assertIsNone(parsed)
                self.assertEqual(diagnostic, expected)

    def test_cli_parse_error_precedes_a_modeled_dispatch_failure(self) -> None:
        case = load_case("cli-package-failure.json")
        invalid_usage = load_case("cli-invalid-usage.json")
        case["input"]["options"]["argv"] = ["--unknown"]
        case["expected"] = copy.deepcopy(invalid_usage["expected"])
        case["expected"]["case_id"] = case["id"]

        runner.validate_case_document(case, **self._schema_args())
        runner.assert_result_matches(
            case,
            copy.deepcopy(case["expected"]),
            pure_domain_schema=self._schema_args()["pure_domain_schema"],
        )

    def test_validation_allows_repeated_envelope_diagnostic_codes(self) -> None:
        case = load_case("validation-missing-build.json")
        case["input"]["options"]["packages"].append(
            {
                "name": "python/other",
                "rel_path": "code/packages/python/other",
                "language": "python",
                "build_file_state": "missing",
                "build_references": [],
                "is_starlark": False,
                "declared_srcs": [],
                "declared_deps": [],
            }
        )
        case["expected"]["diagnostics"].append(
            {
                "code": "BUILD_FILE_MISSING",
                "severity": "error",
                "path": "code/packages/python/other",
            }
        )

        runner.validate_case_document(case, **self._schema_args())
        runner.assert_result_matches(
            case,
            copy.deepcopy(case["expected"]),
            pure_domain_schema=self._schema_args()["pure_domain_schema"],
        )

    def test_lua_windows_sibling_parity_is_derived_from_snapshot(self) -> None:
        case = load_case("validation-lua-windows-sibling-parity-absent.json")
        runner.validate_case_document(case, **self._schema_args())
        runner.assert_result_matches(
            case,
            copy.deepcopy(case["expected"]),
            pure_domain_schema=self._schema_args()["pure_domain_schema"],
        )

        repaired = copy.deepcopy(case)
        demo = repaired["input"]["options"]["packages"][1]
        demo["windows_build_file_state"] = "present"
        demo["windows_lua_sibling_installs"] = list(
            demo["canonical_lua_sibling_installs"]
        )
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(repaired, **self._schema_args())
        self.assertEqual(raised.exception.code, "EXPECTED_VALIDATION_INCONSISTENT")

    def test_lua_windows_sibling_snapshot_rejects_impossible_state(self) -> None:
        case = load_case("validation-lua-windows-sibling-parity-absent.json")
        demo = case["input"]["options"]["packages"][1]
        demo["windows_lua_sibling_installs"] = ["lua/arithmetic"]
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(case, **self._schema_args())
        self.assertEqual(
            raised.exception.code,
            "CASE_VALIDATION_SNAPSHOT_INCONSISTENT",
        )

    def test_orphan_crate_coverage_is_derived_from_closed_snapshots(self) -> None:
        schema_args = self._schema_args()
        for filename in (
            "validation-orphan-crates-clean.json",
            "validation-orphan-crates-unlisted.json",
            "validation-orphan-exemptions-invalid.json",
            "validation-orphan-exemptions-stale.json",
        ):
            with self.subTest(filename=filename):
                case = load_case(filename)
                runner.validate_case_document(case, **schema_args)
                runner.assert_result_matches(
                    case,
                    copy.deepcopy(case["expected"]),
                    pure_domain_schema=schema_args["pure_domain_schema"],
                )

        dishonest = load_case("validation-orphan-crates-clean.json")
        dishonest["input"]["options"]["orphan_snapshot"]["build_files"][0]["state"] = (
            "empty"
        )
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(dishonest, **schema_args)
        self.assertEqual(raised.exception.code, "EXPECTED_VALIDATION_INCONSISTENT")

        wrong_count = load_case("validation-orphan-crates-clean.json")
        wrong_result = copy.deepcopy(wrong_count["expected"])
        wrong_result["result"]["pending_exemption_count"] = 2
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.assert_result_matches(
                wrong_count,
                wrong_result,
                pure_domain_schema=schema_args["pure_domain_schema"],
            )
        self.assertEqual(raised.exception.code, "RESULT_VALIDATION_INCONSISTENT")

        combined = load_case("validation-orphan-package-roots-clean.json")
        crate_case = load_case("validation-orphan-crates-clean.json")
        combined["input"]["options"]["checks"] = [
            "orphan_crate_coverage",
            "orphan_package_root_coverage",
        ]
        combined["input"]["options"]["orphan_snapshot"] = copy.deepcopy(
            crate_case["input"]["options"]["orphan_snapshot"]
        )
        combined_result = copy.deepcopy(combined["expected"])
        combined_result["result"]["pending_exemption_count"] = 2
        combined["expected"] = copy.deepcopy(combined_result)
        runner.validate_case_document(combined, **schema_args)
        runner.assert_result_matches(
            combined,
            combined_result,
            pure_domain_schema=schema_args["pure_domain_schema"],
        )

        overlap = copy.deepcopy(combined)
        package_snapshot = overlap["input"]["options"][
            "orphan_package_root_snapshot"
        ]
        package_snapshot["roots"] = [
            {
                "path": "code/packages/rust/pending",
                "language": "rust",
                "kind": "package",
                "source_evidence": "code/packages/rust/pending/Cargo.toml",
            }
        ]
        package_snapshot["build_files"] = []
        package_snapshot["exemptions"] = [
            {
                "line": 20,
                "kind": "PENDING",
                "path": "code/packages/rust/pending",
                "reason": "shared pending debt",
            }
        ]
        overlap_result = copy.deepcopy(overlap["expected"])
        overlap_result["result"]["pending_exemption_count"] = 1
        overlap["expected"] = copy.deepcopy(overlap_result)
        runner.validate_case_document(overlap, **schema_args)
        runner.assert_result_matches(
            overlap,
            overlap_result,
            pure_domain_schema=schema_args["pure_domain_schema"],
        )

    def test_orphan_package_root_coverage_is_derived_from_closed_snapshots(
        self,
    ) -> None:
        schema_args = self._schema_args()
        for filename in (
            "validation-orphan-package-roots-clean.json",
            "validation-orphan-package-roots-unlisted.json",
            "validation-orphan-package-root-exemptions-invalid.json",
            "validation-orphan-package-root-exemptions-stale.json",
        ):
            with self.subTest(filename=filename):
                case = load_case(filename)
                runner.validate_case_document(case, **schema_args)
                runner.assert_result_matches(
                    case,
                    copy.deepcopy(case["expected"]),
                    pure_domain_schema=schema_args["pure_domain_schema"],
                )

        wrong_registry = load_case("validation-orphan-package-roots-clean.json")
        wrong_registry["input"]["options"]["orphan_package_root_snapshot"][
            "registry_sha256"
        ] = "0" * 64
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(wrong_registry, **schema_args)
        self.assertEqual(
            raised.exception.code,
            "CASE_SOURCE_REGISTRY_DIGEST_MISMATCH",
        )

        wrong_evidence = load_case("validation-orphan-package-roots-clean.json")
        wrong_evidence["input"]["options"]["orphan_package_root_snapshot"][
            "roots"
        ][0]["source_evidence"] = "code/packages/csharp/alpha/BUILD"
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(wrong_evidence, **schema_args)
        self.assertEqual(
            raised.exception.code,
            "CASE_VALIDATION_SNAPSHOT_INCONSISTENT",
        )

        wrong_count = load_case("validation-orphan-package-roots-clean.json")
        wrong_result = copy.deepcopy(wrong_count["expected"])
        wrong_result["result"]["pending_exemption_count"] = 2
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.assert_result_matches(
                wrong_count,
                wrong_result,
                pure_domain_schema=schema_args["pure_domain_schema"],
            )
        self.assertEqual(raised.exception.code, "RESULT_VALIDATION_INCONSISTENT")

    def test_orphan_package_root_snapshot_rejects_collisions_and_limits(self) -> None:
        schema_args = self._schema_args()
        collision = load_case("validation-orphan-package-roots-clean.json")
        roots = collision["input"]["options"]["orphan_package_root_snapshot"][
            "roots"
        ]
        alias = copy.deepcopy(roots[0])
        alias["path"] = "code/packages/csharp/ALPHA"
        alias["source_evidence"] = "code/packages/csharp/ALPHA/Program.cs"
        roots.append(alias)
        roots.sort(key=lambda item: item["path"])
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(collision, **schema_args)
        self.assertEqual(
            raised.exception.code,
            "CASE_VALIDATION_SNAPSHOT_INCONSISTENT",
        )

        oversized = load_case("validation-orphan-package-roots-clean.json")
        snapshot = oversized["input"]["options"]["orphan_package_root_snapshot"]
        snapshot["exemptions"] = [
            {
                "line": line,
                "kind": "PENDING",
                "path": f"code/packages/python/p{line:04d}",
                "reason": "x" * 400,
            }
            for line in range(1, 8193)
        ]
        with self.assertRaises(runner.ConformanceError) as raised:
            runner._validate_orphan_package_root_snapshot(snapshot, None)
        self.assertEqual(
            raised.exception.code,
            "CASE_VALIDATION_SNAPSHOT_LIMIT_EXCEEDED",
        )

    def test_orphan_snapshot_joins_use_exact_portable_paths(self) -> None:
        schema_args = self._schema_args()
        case_variant = load_case("validation-orphan-crates-clean.json")
        case_variant["input"]["options"]["orphan_snapshot"]["exemptions"][0]["path"] = (
            "code/packages/rust/Compile-only"
        )
        diagnostics, pending_count, _ = runner._expected_orphan_validation(
            case_variant["input"]["options"]
        )
        self.assertEqual(pending_count, 1)
        self.assertIn(
            (
                "ORPHAN_CRATE_UNLISTED",
                "code/packages/rust/compile-only",
            ),
            {(item["code"], item["path"]) for item in diagnostics},
        )
        self.assertTrue(
            any(
                item["code"] == "ORPHAN_EXEMPTION_STALE"
                and item["details"]["problem"] == "MISSING_DIRECTORY"
                for item in diagnostics
            )
        )

        inconsistent = load_case("validation-orphan-crates-clean.json")
        manifests = inconsistent["input"]["options"]["orphan_snapshot"]["manifests"]
        manifests[2]["path"] = "code/packages/rust/Direct"
        manifests.sort(key=lambda item: item["path"])
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(inconsistent, **schema_args)
        self.assertEqual(
            raised.exception.code,
            "CASE_VALIDATION_SNAPSHOT_INCONSISTENT",
        )

    def test_orphan_snapshot_rejects_noncanonical_or_impossible_state(self) -> None:
        schema_args = self._schema_args()
        mutations = (
            lambda snapshot: snapshot["directories"].reverse(),
            lambda snapshot: snapshot["manifests"].append(
                copy.deepcopy(snapshot["manifests"][0])
            ),
            lambda snapshot: snapshot["build_files"][0].__setitem__(
                "path", "code/packages/rust/ancestor/NOT_BUILD"
            ),
            lambda snapshot: snapshot["exemptions"][1].__setitem__("line", 10),
        )
        for mutate in mutations:
            case = load_case("validation-orphan-crates-clean.json")
            mutate(case["input"]["options"]["orphan_snapshot"])
            with self.assertRaises(runner.ConformanceError) as raised:
                runner.validate_case_document(case, **schema_args)
            self.assertEqual(
                raised.exception.code,
                "CASE_VALIDATION_SNAPSHOT_INCONSISTENT",
            )

    def test_tracked_artifact_absence_is_derived_from_closed_snapshots(self) -> None:
        schema_args = self._schema_args()
        for filename in (
            "validation-tracked-artifacts-clean.json",
            "validation-tracked-artifacts-forbidden.json",
            "validation-tracked-artifacts-aliases.json",
            "validation-tracked-artifacts-invalid.json",
            "validation-tracked-artifacts-unicode-boundaries.json",
        ):
            with self.subTest(filename=filename):
                case = load_case(filename)
                runner.validate_case_document(case, **schema_args)
                runner.assert_result_matches(
                    case,
                    copy.deepcopy(case["expected"]),
                    pure_domain_schema=schema_args["pure_domain_schema"],
                )

        dishonest = load_case("validation-tracked-artifacts-clean.json")
        dishonest["input"]["options"]["tracked_artifact_snapshot"]["entries"][0][
            "path"
        ] = "code/node_modules/index.js"
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(dishonest, **schema_args)
        self.assertEqual(raised.exception.code, "EXPECTED_VALIDATION_INCONSISTENT")

    def test_tracked_artifact_snapshot_normalizes_and_redacts_paths(self) -> None:
        forbidden = load_case("validation-tracked-artifacts-forbidden.json")
        diagnostics = runner._expected_tracked_artifact_validation(
            forbidden["input"]["options"]
        )
        self.assertEqual(diagnostics, forbidden["expected"]["diagnostics"])
        self.assertTrue(all("\\" not in item["path"] for item in diagnostics))

        invalid = load_case("validation-tracked-artifacts-invalid.json")
        diagnostics = runner._expected_tracked_artifact_validation(
            invalid["input"]["options"]
        )
        self.assertEqual(diagnostics, invalid["expected"]["diagnostics"])
        serialized = json.dumps(diagnostics, ensure_ascii=False)
        for entry in invalid["input"]["options"]["tracked_artifact_snapshot"][
            "entries"
        ]:
            self.assertNotIn(entry["path"], serialized)

        boundaries = load_case("validation-tracked-artifacts-unicode-boundaries.json")
        diagnostics = runner._expected_tracked_artifact_validation(
            boundaries["input"]["options"]
        )
        self.assertEqual(diagnostics, boundaries["expected"]["diagnostics"])
        forbidden = [
            item["path"]
            for item in diagnostics
            if item["code"] == "TRACKED_ARTIFACT_FORBIDDEN"
        ]
        self.assertEqual(
            forbidden,
            [
                "\ue000/node_modules/b",
                "\U00010000/node_modules/a",
                (
                    "\U0001cce3\U0001cce4\U0001ccd9\U0001ccda_"
                    "\U0001cce2\U0001cce4\U0001ccd9\U0001ccea"
                    "\U0001cce1\U0001ccda\U0001cce8/version.txt"
                ),
            ],
        )

    def test_tracked_artifact_snapshot_requires_increasing_ordinals(self) -> None:
        schema_args = self._schema_args()
        for ordinals in ((1, 1, 3), (2, 1, 3)):
            with self.subTest(ordinals=ordinals):
                case = load_case("validation-tracked-artifacts-forbidden.json")
                entries = case["input"]["options"]["tracked_artifact_snapshot"][
                    "entries"
                ]
                for entry, ordinal in zip(entries, ordinals, strict=True):
                    entry["ordinal"] = ordinal
                with self.assertRaises(runner.ConformanceError) as raised:
                    runner.validate_case_document(case, **schema_args)
                self.assertEqual(
                    raised.exception.code,
                    "CASE_VALIDATION_SNAPSHOT_INCONSISTENT",
                )

    def test_tracked_artifact_path_problem_registry_is_stable(self) -> None:
        cases = {
            "": "EMPTY",
            "a" * 513: "TOO_LONG",
            "code/e\u0301/file": "NON_NFC",
            "/code/file": "ABSOLUTE",
            "C:\\code\\file": "DRIVE_QUALIFIED",
            "code//file": "EMPTY_SEGMENT",
            "code/trailing/": "EMPTY_SEGMENT",
            "code\\trailing\\": "EMPTY_SEGMENT",
            "code/../file": "DOT_SEGMENT",
            "code/file.": "TRAILING_DOT_OR_SPACE",
            "code/file?.txt": "UNSAFE_CHARACTER",
            "code/CON.txt": "RESERVED_BASENAME",
        }
        for path, problem in cases.items():
            with self.subTest(path=path):
                normalized, actual_problem = runner._normalize_tracked_artifact_path(
                    path
                )
                self.assertIsNone(normalized)
                self.assertEqual(actual_problem, problem)
        self.assertEqual(
            runner._normalize_tracked_artifact_path("code\\src\\file.ts"),
            ("code/src/file.ts", None),
        )

    def test_remaining_validation_oracles_are_derived_from_snapshots(self) -> None:
        filenames = (
            "validation-clean-full.json",
            "validation-dependency-oracles.json",
            "validation-starlark-declarations-invalid.json",
            "validation-identity-manifest-ambiguous.json",
            "validation-toolchain-unsupported.json",
            "validation-path-unsafe.json",
        )
        schema_args = self._schema_args()
        for filename in filenames:
            with self.subTest(filename=filename):
                case = load_case(filename)
                runner.validate_case_document(case, **schema_args)
                runner.assert_result_matches(
                    case,
                    copy.deepcopy(case["expected"]),
                    pure_domain_schema=schema_args["pure_domain_schema"],
                )

    def test_validation_rejects_unknown_duplicate_and_cyclic_graph_inputs(
        self,
    ) -> None:
        schema_args = self._schema_args()

        unknown = load_case("validation-dependency-oracles.json")
        unknown["input"]["options"]["dependency_edges"][0][0] = "python/missing"
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(unknown, **schema_args)
        self.assertEqual(raised.exception.code, "CASE_EDGE_UNKNOWN")

        duplicate = load_case("validation-dependency-oracles.json")
        duplicate["input"]["options"]["packages"].append(
            copy.deepcopy(duplicate["input"]["options"]["packages"][0])
        )
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(duplicate, **schema_args)
        self.assertEqual(raised.exception.code, "CASE_PACKAGE_DUPLICATE")

        cyclic = load_case("validation-dependency-oracles.json")
        cyclic["input"]["options"]["dependency_edges"].append(
            ["python/app", "python/core"]
        )
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(cyclic, **schema_args)
        self.assertEqual(raised.exception.code, "CASE_EDGE_CYCLE")

    def test_validation_result_cannot_self_assert_a_dishonest_outcome(self) -> None:
        case = load_case("validation-path-unsafe.json")
        actual = copy.deepcopy(case["expected"])
        actual["outcome"] = "ok"
        actual["result"] = {"valid": True, "diagnostic_codes": []}
        actual["diagnostics"] = []
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.assert_result_matches(
                case,
                actual,
                pure_domain_schema=self._schema_args()["pure_domain_schema"],
            )
        self.assertEqual(raised.exception.code, "RESULT_VALIDATION_INCONSISTENT")

    def test_starlark_load_scanner_handles_lexical_literal_forms(self) -> None:
        commented = load_case("starlark-structured-context.json")
        commented["workspace"]["files"][0]["content_utf8"] = (
            '# load("../../../../../outside.star", "x")\n'
            + commented["workspace"]["files"][0]["content_utf8"]
        )
        runner.validate_case_document(commented, **self._schema_args())

        escaping_literals = (
            '"../../../../../outside.star"',
            'r"../../../../../outside.star"',
            'b"../../../../../outside.star"',
            '"""../../../../../outside.star"""',
        )
        for literal in escaping_literals:
            with self.subTest(literal=literal):
                escaping = load_case("starlark-structured-context.json")
                escaping["workspace"]["files"][0]["content_utf8"] = escaping[
                    "workspace"
                ]["files"][0]["content_utf8"].replace(
                    '"code/build/defs.star"',
                    literal,
                )
                with self.assertRaises(runner.ConformanceError) as raised:
                    runner.validate_case_document(escaping, **self._schema_args())
                self.assertEqual(
                    raised.exception.code,
                    "EXPECTED_STARLARK_MODULE_ERROR_INVALID",
                )

        spaced = load_case("starlark-structured-context.json")
        spaced["workspace"]["files"][0]["content_utf8"] = spaced["workspace"]["files"][
            0
        ]["content_utf8"].replace("load(", "load (", 1)
        runner.validate_case_document(spaced, **self._schema_args())

        member = load_case("starlark-structured-context.json")
        member["workspace"]["files"][0]["content_utf8"] = (
            'rules.load("../../../../../outside.star")\n'
            + member["workspace"]["files"][0]["content_utf8"]
        )
        runner.validate_case_document(member, **self._schema_args())

        split = load_case("starlark-structured-context.json")
        split["workspace"]["files"][0]["content_utf8"] = split["workspace"]["files"][0][
            "content_utf8"
        ].replace("load(", "load\n(", 1)
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(split, **self._schema_args())
        self.assertEqual(
            raised.exception.code,
            "EXPECTED_STARLARK_MODULE_ERROR_INVALID",
        )

    def test_starlark_metering_corpus_closes_every_budget(self) -> None:
        expected_errors = {
            "starlark-meter-step-limit.json": "STARLARK_STEP_LIMIT",
            "starlark-meter-recursion-limit.json": "STARLARK_RECURSION_LIMIT",
            "starlark-meter-aggregate-limit.json": "STARLARK_AGGREGATE_LIMIT",
            "starlark-meter-range-limit.json": "STARLARK_RANGE_LIMIT",
            "starlark-meter-value-limit.json": "STARLARK_VALUE_LIMIT",
            "starlark-meter-load-depth-limit.json": "STARLARK_LOAD_DEPTH_LIMIT",
            "starlark-meter-module-limit.json": "STARLARK_MODULE_LIMIT",
            "starlark-meter-load-cycle.json": "STARLARK_LOAD_CYCLE",
            "starlark-meter-output-limit.json": "STARLARK_OUTPUT_LIMIT",
        }

        boundary = load_case("starlark-meter-boundary.json")
        limits = boundary["input"]["options"]["evaluation_limits"]
        self.assertIn("range_items", limits)
        self.assertIn("value_bytes", limits)
        self.assertEqual(boundary["expected"]["outcome"], "ok")
        runner.validate_case_document(boundary, **self._schema_args())

        for filename, code in expected_errors.items():
            with self.subTest(filename=filename):
                case = load_case(filename)
                diagnostics = case["expected"]["diagnostics"]
                self.assertEqual(case["expected"]["outcome"], "error")
                self.assertEqual(case["expected"]["result"], {})
                self.assertEqual([item["code"] for item in diagnostics], [code])
                self.assertEqual(diagnostics[0]["severity"], "error")
                self.assertIn("path", diagnostics[0])
                runner.validate_case_document(case, **self._schema_args())

        cycle = load_case("starlark-meter-load-cycle.json")
        staged = runner.preflight_workspace(cycle)
        self.assertEqual(
            runner._starlark_module_error(cycle["input"]["options"], staged),
            ("STARLARK_LOAD_CYCLE", "code/build/a.star"),
        )

    def test_toolchain_detection_ignores_unscheduled_unsupported_packages(
        self,
    ) -> None:
        case = load_case("toolchain-detection-empty.json")
        case["input"]["options"]["packages"].append(
            {
                "name": "zig/unused",
                "language": "zig",
                "build_files": {"BUILD": ""},
            }
        )

        runner.validate_case_document(case, **self._schema_args())

    def test_toolchain_declaration_corpus_closes_selection_and_platforms(
        self,
    ) -> None:
        filenames = (
            "toolchain-detection-declarations.json",
            "toolchain-detection-crlf-grammar.json",
            "toolchain-detection-affected-only.json",
            "toolchain-detection-force-full.json",
            "toolchain-detection-platform-windows.json",
            "toolchain-detection-platform-linux.json",
            "toolchain-detection-platform-darwin.json",
        )
        for filename in filenames:
            with self.subTest(filename=filename):
                case = load_case(filename)
                runner.validate_case_document(case, **self._schema_args())
                self.assertEqual(
                    runner._expected_toolchains(case["input"]["options"]),
                    case["expected"]["result"]["toolchains"],
                )

    def test_toolchain_declarations_strip_only_crlf_carriage_return(self) -> None:
        self.assertEqual(
            runner._extra_toolchain_declarations("# needs-toolchain: python\r\n"),
            ["python"],
        )
        self.assertEqual(
            runner._extra_toolchain_declarations("# needs-toolchain: ruby\r"),
            [],
        )
        self.assertEqual(
            runner._extra_toolchain_declarations("# needs-toolchain: lua\r  "),
            [],
        )

    def test_toolchain_force_full_requires_null_selection(self) -> None:
        case = load_case("toolchain-detection-force-full.json")
        case["input"]["options"]["scheduled_packages"] = ["rust/app"]
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(case, **self._schema_args())
        self.assertEqual(
            raised.exception.code,
            "CASE_TOOLCHAIN_FORCE_SELECTION_INVALID",
        )

    def test_toolchain_build_snapshots_are_byte_and_line_bounded(self) -> None:
        for content in (
            "é" * (runner.MAX_TOOLCHAIN_BUILD_BYTES // 2 + 1),
            "\n" * runner.MAX_TOOLCHAIN_BUILD_LINES,
        ):
            with self.subTest(encoded_bytes=len(content.encode("utf-8"))):
                case = load_case("toolchain-detection-declarations.json")
                package = case["input"]["options"]["packages"][0]
                package["build_files"]["BUILD"] = content
                with self.assertRaises(runner.ConformanceError) as raised:
                    runner.validate_case_document(case, **self._schema_args())
                self.assertEqual(
                    raised.exception.code,
                    "CASE_TOOLCHAIN_SNAPSHOT_LIMIT_EXCEEDED",
                )

    def test_sharding_ignores_unscheduled_unreferenced_toolchains(self) -> None:
        case = load_case("sharding-prerequisite-closed.json")
        case["input"]["options"]["packages"].append(
            {
                "name": "zig/unused",
                "language": "zig",
                "build_command_count": 0,
            }
        )

        runner.validate_case_document(case, **self._schema_args())

    def test_source_collection_corpus_closes_registry_modes_and_links(self) -> None:
        expected_components = {
            ".git",
            ".hg",
            ".svn",
            ".venv",
            ".tox",
            ".mypy_cache",
            ".pytest_cache",
            ".ruff_cache",
            ".stack-work",
            "__pycache__",
            "node_modules",
            "vendor",
            "dist",
            "dist-newstyle",
            "_build",
            "blib",
            "build",
            "target",
            ".claude",
            "Pods",
            ".gradle",
            ".dart_tool",
            "gradle-build",
            "deps",
            ".build",
            ".cargo",
            "cover",
        }
        cases = [
            load_case("source-collection-extension.json"),
            load_case("source-collection-declared.json"),
        ]
        self.assertEqual(
            {case["input"]["options"]["mode"] for case in cases},
            {"extension", "declared_sources"},
        )

        registry = runner.load_document(
            FIXTURE_ROOT / "language-source-input-registry.json"
        )
        registry_digest = runner.source_input_registry_digest(registry)

        for case in cases:
            options = case["input"]["options"]
            self.assertEqual(options["language"], "ocaml")
            self.assertEqual(options["registry_sha256"], registry_digest)
            self.assertNotIn("include_extensions", options)
            self.assertNotIn("special_filenames", options)
            candidates = case["input"]["options"]["candidates"]
            excluded_components = {
                candidate["path"].split("/")[1]
                for candidate in candidates
                if candidate["path"].startswith("excluded-")
            }
            self.assertEqual(excluded_components, expected_components)
            self.assertEqual(
                {candidate["kind"] for candidate in candidates},
                {"file", "symlink", "reparse_point"},
            )
            included = {entry["path"] for entry in case["expected"]["result"]["files"]}
            self.assertTrue(
                {
                    "case/_Build/generated.ml",
                    "near/Build/generated.ml",
                    "near/Blib/generated.ml",
                    "near/Dist-newstyle/generated.ml",
                    "near/_build-example/generated.ml",
                    "near/blib-example/generated.ml",
                    "near/dist-newstyle-example/generated.ml",
                }.issubset(included)
            )
            self.assertTrue(
                all(
                    not path.startswith(("excluded-", "linked/", "reparse/"))
                    for path in included
                )
            )

        role_case = load_case("source-collection-registry-roles.json")
        role_options = role_case["input"]["options"]
        included = {
            entry["path"]
            for entry in runner._expected_source_collection(role_options, registry)
        }
        self.assertIn("required_capabilities.json", included)
        self.assertNotIn("nested/required_capabilities.json", included)
        self.assertNotIn("nested/pubspec.yaml", included)
        self.assertNotIn("other/lib.rs", included)
        self.assertIn("android/gradle.properties", included)
        self.assertIn(
            "android/gradle/wrapper/gradle-wrapper.properties",
            included,
        )
        self.assertNotIn("android/key.properties", included)
        self.assertNotIn("android/local.properties", included)

        engram_case = load_case("source-collection-engram-wasm-exact-inputs.json")
        engram_options = engram_case["input"]["options"]
        self.assertEqual(engram_options["registry_sha256"], registry_digest)
        self.assertEqual(
            runner._expected_source_collection(engram_options, registry),
            engram_case["expected"]["result"]["files"],
        )
        engram_included = {
            entry["path"]
            for entry in engram_case["expected"]["result"]["files"]
        }
        self.assertNotIn("js/sibling.mjs", engram_included)
        self.assertNotIn("pkg/engram_engine_copy.wasm", engram_included)
        declared_engram = copy.deepcopy(engram_options)
        declared_engram["mode"] = "declared_sources"
        declared_engram["declared_srcs"] = ["unrelated/**"]
        self.assertEqual(
            runner._expected_source_collection(declared_engram, registry),
            engram_case["expected"]["result"]["files"],
        )
        case_variants = copy.deepcopy(engram_options)
        case_variants["candidates"] = [
            {
                "path": "js/Smoke.mjs",
                "kind": "file",
                "content_hex": "736f757263650a",
            },
            {
                "path": "pkg/Engram_engine.wasm",
                "kind": "file",
                "content_hex": "736f757263650a",
            },
        ]
        self.assertEqual(
            runner._expected_source_collection(case_variants, registry),
            [],
        )

        for case_name in (
            "source-collection-typescript-blog-exact-inputs.json",
            "source-collection-typescript-landing-page-exact-inputs.json",
            "source-collection-typescript-site-foreign-package.json",
        ):
            site_case = load_case(case_name)
            site_options = site_case["input"]["options"]
            self.assertEqual(site_options["registry_sha256"], registry_digest)
            self.assertEqual(
                runner._expected_source_collection(site_options, registry),
                site_case["expected"]["result"]["files"],
            )

        for invalid_root in (
            "code/sites/unreviewed",
            "code/sites/blog/nested",
        ):
            invalid_site = copy.deepcopy(
                load_case("source-collection-typescript-blog-exact-inputs.json")[
                    "input"
                ]["options"]
            )
            invalid_site["package_root"] = invalid_root
            with self.subTest(package_root=invalid_root), self.assertRaises(
                runner.ConformanceError
            ):
                runner._expected_source_collection(invalid_site, registry)

        landing_case = load_case(
            "source-collection-typescript-landing-page-exact-inputs.json"
        )
        wrong_case = copy.deepcopy(landing_case["input"]["options"])
        wrong_case["candidates"] = [
            {
                "path": "Landing.css",
                "kind": "file",
                "content_hex": "736f757263650a",
            }
        ]
        self.assertEqual(runner._expected_source_collection(wrong_case, registry), [])
        other_rust_package = copy.deepcopy(engram_options)
        other_rust_package["package_root"] = "code/packages/rust/task-wasm"
        other_rust_package["candidates"] = [
            {
                "path": "js/smoke.mjs",
                "kind": "file",
                "content_hex": "736f757263650a",
            }
        ]
        self.assertEqual(
            runner._expected_source_collection(other_rust_package, registry),
            [],
        )

        wrong_digest = copy.deepcopy(role_options)
        wrong_digest["registry_sha256"] = "0" * 64
        with self.assertRaises(runner.ConformanceError) as raised:
            runner._expected_source_collection(wrong_digest, registry)
        self.assertEqual(
            raised.exception.code,
            "CASE_SOURCE_REGISTRY_DIGEST_MISMATCH",
        )

        unknown_language = copy.deepcopy(role_options)
        unknown_language["language"] = "zig"
        with self.assertRaises(runner.ConformanceError) as raised:
            runner._expected_source_collection(unknown_language, registry)
        self.assertEqual(raised.exception.code, "CASE_SOURCE_LANGUAGE_UNKNOWN")

        changed = copy.deepcopy(role_options)
        capability = next(
            candidate
            for candidate in changed["candidates"]
            if candidate["path"] == "required_capabilities.json"
        )
        capability["content_hex"] = "6368616e6765640a"
        before = {
            entry["path"]: entry["digest"]
            for entry in runner._expected_source_collection(role_options, registry)
        }
        after = {
            entry["path"]: entry["digest"]
            for entry in runner._expected_source_collection(changed, registry)
        }
        self.assertNotEqual(
            before["required_capabilities.json"],
            after["required_capabilities.json"],
        )

    def test_declared_source_glob_work_is_bounded_across_candidates(self) -> None:
        self.assertIsNotNone(runner.portable_glob_error("src/[a--!].cs"))
        registry = runner.load_document(
            FIXTURE_ROOT / "language-source-input-registry.json"
        )
        options = {
            "language": "csharp",
            "package_root": "code/packages/csharp/demo",
            "mode": "declared_sources",
            "registry_sha256": runner.source_input_registry_digest(registry),
            "declared_srcs": [
                f"unmatched/{'a' * 220}{index:03d}*.cs" for index in range(256)
            ],
            "candidates": [
                {
                    "path": f"src/file{index:03d}.cs",
                    "kind": "file",
                    "content_hex": "61",
                }
                for index in range(100)
            ],
        }

        with self.assertRaises(runner.ConformanceError) as raised:
            runner._expected_source_collection(options, registry)
        self.assertEqual(raised.exception.code, "SOURCE_HASH_LIMIT_EXCEEDED")

    def test_repository_source_collection_closes_shared_and_pruned_boundaries(
        self,
    ) -> None:
        boundary = runner.load_document(
            FIXTURE_ROOT / "repository-source-input-boundary.json"
        )
        boundary_digest = runner.repository_source_input_boundary_digest(boundary)
        case_names = [
            "source-collection-repository-cross-language-workspace.json",
            "source-collection-repository-dart-hash-map.json",
            "source-collection-repository-direct-build-inputs.json",
            "source-collection-repository-link-boundaries.json",
            "source-collection-repository-python-workspace.json",
            "source-collection-repository-rust-boundary.json",
            "source-collection-repository-rust-game-clock-exact-inputs.json",
            "source-collection-repository-rust-fixed-point-exact-inputs.json",
            "source-collection-repository-swift-hash-map.json",
            "source-collection-repository-starlark-load.json",
            "source-collection-repository-typescript-program-shared.json",
            "source-collection-repository-typescript-shared.json",
            "source-collection-repository-typescript-game-input-frame-proof-inputs.json",
            "source-collection-repository-visicalc-deno-cross-package.json",
        ]
        cases = [load_case(name) for name in case_names]

        for case in cases:
            with self.subTest(case=case["id"]):
                options = case["input"]["options"]
                self.assertEqual(case["input"]["operation"], "source_collection")
                self.assertEqual(options["mode"], "repository_boundary")
                self.assertEqual(options["boundary_sha256"], boundary_digest)
                self.assertEqual(
                    runner._expected_repository_source_collection(options, boundary),
                    case["expected"]["result"]["files"],
                )
                runner.validate_case_document(case, **self._schema_args())

        rust_options = copy.deepcopy(cases[0]["input"]["options"])
        rust_options["boundary_sha256"] = "0" * 64
        with self.assertRaises(runner.ConformanceError) as raised:
            runner._expected_repository_source_collection(rust_options, boundary)
        self.assertEqual(
            raised.exception.code,
            "CASE_REPOSITORY_SOURCE_BOUNDARY_DIGEST_MISMATCH",
        )

        unmatched = copy.deepcopy(cases[1]["input"]["options"])
        unmatched["package_root"] = "code/programs/typescript/unregistered"
        self.assertEqual(
            runner._expected_repository_source_collection(unmatched, boundary),
            [],
        )

        excluded = copy.deepcopy(
            load_case("source-collection-repository-rust-boundary.json")["input"][
                "options"
            ]
        )
        excluded["package_root"] = "code/packages/rust/os-kernel"
        self.assertEqual(
            runner._expected_repository_source_collection(excluded, boundary),
            [],
        )

        mismatched_language = copy.deepcopy(cases[1])
        mismatched_language["input"]["options"]["language"] = "rust"
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(
                mismatched_language,
                **self._schema_args(),
            )
        self.assertEqual(
            raised.exception.code,
            "CASE_REPOSITORY_SOURCE_ROOT_LANGUAGE_MISMATCH",
        )

    def test_repository_boundary_reverse_diff_is_exact_and_digest_pinned(
        self,
    ) -> None:
        boundary = runner.load_document(
            FIXTURE_ROOT / "repository-source-input-boundary.json"
        )
        case = load_case("diff-selection-repository-boundary.json")
        options = case["input"]["options"]

        self.assertEqual(
            runner._expected_diff_selection(
                options,
                case["input"]["changed_paths"],
                boundary,
            ),
            (
                {"swift/conduit"},
                {"swift/conduit", "swift/app"},
                {"swift/base"},
            ),
        )
        runner.validate_case_document(
            case,
            **self._schema_args(),
            repository_source_input_boundary=boundary,
        )

        mismatched = copy.deepcopy(case)
        mismatched["input"]["options"]["boundary_sha256"] = "0" * 64
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(
                mismatched,
                **self._schema_args(),
                repository_source_input_boundary=boundary,
            )
        self.assertEqual(
            raised.exception.code,
            "CASE_REPOSITORY_SOURCE_BOUNDARY_DIGEST_MISMATCH",
        )

        near_path = copy.deepcopy(case)
        near_path["input"]["changed_paths"] = [
            "code/packages/rust/Cargo.toml.backup"
        ]
        self.assertEqual(
            runner._expected_diff_selection(
                near_path["input"]["options"],
                near_path["input"]["changed_paths"],
                boundary,
            ),
            "DIFF_UNKNOWN_PATH",
        )

    def test_shared_repository_input_selects_all_declared_consumers(self) -> None:
        boundary = runner.load_document(
            FIXTURE_ROOT / "repository-source-input-boundary.json"
        )
        case = load_case("diff-selection-shared-input-multiconsumer.json")
        self.assertEqual(
            runner._expected_diff_selection(
                case["input"]["options"],
                case["input"]["changed_paths"],
                boundary,
            ),
            (
                {"swift/conduit", "swift/sha256-native"},
                {"swift/app", "swift/conduit", "swift/sha256-native"},
                {"swift/base"},
            ),
        )
        runner.validate_case_document(
            case,
            **self._schema_args(),
            repository_source_input_boundary=boundary,
        )

    def test_warrant_corpus_inputs_select_both_rust_consumers(self) -> None:
        boundary = runner.load_document(
            FIXTURE_ROOT / "repository-source-input-boundary.json"
        )
        options = copy.deepcopy(
            load_case("diff-selection-shared-input-multiconsumer.json")["input"][
                "options"
            ]
        )
        options["packages"] = [
            {
                "name": "rust/warrant-grammar",
                "rel_path": "code/packages/rust/warrant-grammar",
                "source_mode": "strict_globs",
                "source_globs": ["src/**/*.rs", "examples/**/*.rs", "tests/**/*.rs"],
            },
            {
                "name": "rust/ca-assurance-report",
                "rel_path": "code/packages/rust/ca-assurance-report",
                "source_mode": "strict_globs",
                "source_globs": ["src/**/*.rs", "tests/**/*.rs"],
            },
        ]
        options["edges"] = []

        inputs = [
            "code/scripts/tests/test_warrant_corpus_oracle.py",
            "code/scripts/warrant_corpus_oracle.py",
            "code/specs/ct-compare.warrant",
            "code/specs/fixtures/ct-compare-warrant-v1/cases.tfv",
            "code/specs/fixtures/ct-compare-warrant-v1/corpus.json",
            "code/specs/fixtures/ct-compare-warrant-v1/consumers.json",
            "code/specs/fixtures/ct-compare-warrant-v1/consumers.schema.json",
        ]
        for changed_path in inputs:
            with self.subTest(changed_path=changed_path):
                self.assertEqual(
                    runner._expected_diff_selection(options, [changed_path], boundary),
                    (
                        {"rust/warrant-grammar", "rust/ca-assurance-report"},
                        {"rust/warrant-grammar", "rust/ca-assurance-report"},
                        set(),
                    ),
                )

    def test_hashing_cache_sorts_local_and_boundary_union_by_raw_utf8(self) -> None:
        case = load_case("hashing-cache-local-boundary-union.json")
        expected = case["expected"]["result"]
        package_digest, dependencies_digest, combined_digest = (
            runner._expected_hashes(
                case["input"]["options"],
                runner.preflight_workspace(case),
            )
        )

        self.assertEqual(package_digest, expected["package_digest"])
        self.assertEqual(dependencies_digest, expected["dependencies_digest"])
        self.assertEqual(combined_digest, expected["combined_digest"])
        runner.validate_case_document(case, **self._schema_args())

    def test_dependency_only_change_and_failed_prior_are_neutral_hash_cases(
        self,
    ) -> None:
        before = load_case("hashing-cache-dependency-order-before.json")
        after = load_case("hashing-cache-dependency-change-after.json")
        failed = load_case("hashing-cache-failed-prior-record.json")

        for case in (before, after, failed):
            with self.subTest(case=case["id"]):
                options = case["input"]["options"]
                result = case["expected"]["result"]
                self.assertEqual(
                    runner._expected_hashes(options, runner.preflight_workspace(case)),
                    (
                        result["package_digest"],
                        result["dependencies_digest"],
                        result["combined_digest"],
                    ),
                )
                runner.validate_case_document(case, **self._schema_args())

        before_options = before["input"]["options"]
        after_options = after["input"]["options"]
        failed_options = failed["input"]["options"]
        before_result = before["expected"]["result"]
        after_result = after["expected"]["result"]
        failed_result = failed["expected"]["result"]

        self.assertEqual(before["workspace"], after["workspace"])
        self.assertEqual(before["workspace"], failed["workspace"])
        self.assertEqual(
            before_options["include_paths"], after_options["include_paths"]
        )
        self.assertEqual(
            before_options["dependency_digests"], failed_options["dependency_digests"]
        )
        self.assertEqual(
            [entry["package"] for entry in before_options["dependency_digests"]],
            ["python/zeta", "python/alpha"],
            "fixture order must challenge package-name sorting",
        )
        self.assertEqual(len(after_options["dependency_digests"]), 2)
        self.assertEqual(
            [entry["package"] for entry in after_options["dependency_digests"]],
            ["python/zeta", "python/alpha"],
        )
        self.assertEqual(
            before_options["dependency_digests"][1],
            after_options["dependency_digests"][1],
        )
        self.assertNotEqual(
            before_options["dependency_digests"][0]["digest"],
            after_options["dependency_digests"][0]["digest"],
        )
        reordered = copy.deepcopy(before_options)
        reordered["dependency_digests"].reverse()
        self.assertEqual(
            runner._expected_hashes(reordered, runner.preflight_workspace(before)),
            (
                before_result["package_digest"],
                before_result["dependencies_digest"],
                before_result["combined_digest"],
            ),
        )
        self.assertEqual(
            before_result["package_digest"], after_result["package_digest"]
        )
        self.assertNotEqual(
            before_result["dependencies_digest"], after_result["dependencies_digest"]
        )
        self.assertNotEqual(
            before_result["combined_digest"], after_result["combined_digest"]
        )
        self.assertEqual(
            before_options["prior_cache"]["combined_digest"],
            before_result["combined_digest"],
        )
        self.assertEqual(
            after_options["prior_cache"]["combined_digest"],
            before_result["combined_digest"],
        )
        self.assertEqual(before_result["cache_status"], "hit")
        self.assertEqual(before_result["invalidated_packages"], [])
        self.assertEqual(after_result["cache_status"], "miss")
        self.assertEqual(
            after_result["invalidated_packages"], ["python/app", "python/demo"]
        )
        self.assertEqual(failed_options["prior_cache"]["status"], "failed")
        self.assertEqual(
            failed_options["prior_cache"]["combined_digest"],
            before_result["combined_digest"],
        )
        self.assertEqual(
            failed_result["combined_digest"], before_result["combined_digest"]
        )
        self.assertEqual(failed_result["cache_status"], "miss")
        self.assertEqual(
            failed_result["invalidated_packages"], ["python/app", "python/demo"]
        )

        bad = copy.deepcopy(before)
        bad["expected"]["result"]["dependencies_digest"] = "0" * 64
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(bad, **self._schema_args())
        self.assertEqual(raised.exception.code, "EXPECTED_HASH_MISMATCH")

    def test_shared_input_changes_both_consumers_source_and_package_digests(
        self,
    ) -> None:
        boundary = runner.load_document(
            FIXTURE_ROOT / "repository-source-input-boundary.json"
        )
        shared_path = "code/packages/rust/Cargo.toml"
        evidence = {}

        for consumer in ("conduit", "sha256-native"):
            source_cases = {}
            hash_cases = {}
            for snapshot in ("before", "after"):
                source = load_case(
                    f"source-collection-shared-input-{consumer}-{snapshot}.json"
                )
                hashing = load_case(
                    f"hashing-cache-shared-input-{consumer}-{snapshot}.json"
                )
                with self.subTest(consumer=consumer, snapshot=snapshot):
                    self.assertEqual(
                        source["input"]["options"]["package_root"],
                        f"code/packages/swift/{consumer}",
                    )
                    self.assertEqual(
                        runner._expected_repository_source_collection(
                            source["input"]["options"], boundary
                        ),
                        source["expected"]["result"]["files"],
                    )
                    self.assertEqual(
                        [
                            item["path"]
                            for item in source["expected"]["result"]["files"]
                        ],
                        [shared_path],
                    )
                    runner.validate_case_document(source, **self._schema_args())

                    workspace = runner.preflight_workspace(hashing)
                    self.assertEqual(
                        runner._expected_hashes(hashing["input"]["options"], workspace),
                        (
                            hashing["expected"]["result"]["package_digest"],
                            hashing["expected"]["result"]["dependencies_digest"],
                            hashing["expected"]["result"]["combined_digest"],
                        ),
                    )
                    self.assertIn(
                        shared_path, hashing["input"]["options"]["include_paths"]
                    )
                    runner.validate_case_document(hashing, **self._schema_args())
                source_cases[snapshot] = source
                hash_cases[snapshot] = hashing

            before_source = source_cases["before"]
            after_source = source_cases["after"]
            before_hashing = hash_cases["before"]
            after_hashing = hash_cases["after"]
            local_path = f"code/packages/swift/{consumer}/Package.swift"
            self.assertEqual(
                before_hashing["input"]["options"]["include_paths"],
                after_hashing["input"]["options"]["include_paths"],
            )
            self.assertEqual(
                set(before_hashing["input"]["options"]["include_paths"]),
                {shared_path, local_path},
            )
            self.assertEqual(
                before_source["input"]["options"]["candidates"][0]["path"], shared_path
            )
            self.assertEqual(
                after_source["input"]["options"]["candidates"][0]["path"], shared_path
            )
            self.assertNotEqual(
                before_source["expected"]["result"]["files"][0]["digest"],
                after_source["expected"]["result"]["files"][0]["digest"],
            )
            before_files = {
                item["path"]: item["content_utf8"]
                for item in before_hashing["workspace"]["files"]
            }
            after_files = {
                item["path"]: item["content_utf8"]
                for item in after_hashing["workspace"]["files"]
            }
            self.assertEqual(set(before_files), set(after_files))
            self.assertEqual(
                [path for path in before_files if path != shared_path],
                [path for path in after_files if path != shared_path],
            )
            self.assertEqual(
                {
                    path: content
                    for path, content in before_files.items()
                    if path != shared_path
                },
                {
                    path: content
                    for path, content in after_files.items()
                    if path != shared_path
                },
            )
            self.assertNotEqual(before_files[shared_path], after_files[shared_path])
            self.assertEqual(
                before_source["expected"]["result"]["files"][0]["digest"],
                hashlib.sha256(before_files[shared_path].encode("utf-8")).hexdigest(),
            )
            self.assertEqual(
                after_source["expected"]["result"]["files"][0]["digest"],
                hashlib.sha256(after_files[shared_path].encode("utf-8")).hexdigest(),
            )
            self.assertEqual(
                before_hashing["input"]["options"]["dependency_digests"],
                after_hashing["input"]["options"]["dependency_digests"],
            )
            self.assertEqual(
                before_hashing["expected"]["result"]["dependencies_digest"],
                after_hashing["expected"]["result"]["dependencies_digest"],
            )
            self.assertEqual(
                after_hashing["input"]["options"]["prior_cache"],
                {
                    "state": "record",
                    "combined_digest": before_hashing["expected"]["result"][
                        "combined_digest"
                    ],
                    "status": "success",
                },
            )
            self.assertEqual(
                after_hashing["expected"]["result"]["cache_status"], "miss"
            )
            for field in ("package_digest", "combined_digest"):
                self.assertNotEqual(
                    before_hashing["expected"]["result"][field],
                    after_hashing["expected"]["result"][field],
                )
            evidence[consumer] = (source_cases, hash_cases)

        conduit_sources, conduit_hashes = evidence["conduit"]
        sha256_sources, sha256_hashes = evidence["sha256-native"]
        for snapshot in ("before", "after"):
            self.assertEqual(
                conduit_sources[snapshot]["input"]["options"]["candidates"][0],
                sha256_sources[snapshot]["input"]["options"]["candidates"][0],
            )
            self.assertEqual(
                conduit_sources[snapshot]["expected"]["result"]["files"],
                sha256_sources[snapshot]["expected"]["result"]["files"],
            )
            for hashing in (conduit_hashes[snapshot], sha256_hashes[snapshot]):
                shared_file = next(
                    item
                    for item in hashing["workspace"]["files"]
                    if item["path"] == shared_path
                )
                self.assertEqual(
                    hashlib.sha256(
                        shared_file["content_utf8"].encode("utf-8")
                    ).hexdigest(),
                    conduit_sources[snapshot]["expected"]["result"]["files"][0][
                        "digest"
                    ],
                )

    def test_dependency_cycles_are_rejected_without_recursion(self) -> None:
        cyclic = load_case("diff-selection-transitive.json")
        cyclic["input"]["options"]["edges"].append(["python/app", "python/base"])
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(cyclic, **self._schema_args())
        self.assertEqual(raised.exception.code, "CASE_EDGE_CYCLE")

        names = {f"python/package-{index}" for index in range(2000)}
        edges = [
            [f"python/package-{index}", f"python/package-{index + 1}"]
            for index in range(1999)
        ]
        edges.append(["python/package-1999", "python/package-0"])
        with self.assertRaises(runner.ConformanceError) as raised:
            runner._validate_known_edges(edges, names)
        self.assertEqual(raised.exception.code, "CASE_EDGE_CYCLE")

    def test_graph_oracle_covers_shapes_and_stable_cycle_error(self) -> None:
        expected_levels = {
            "graph-isolated.json": [["python/isolated"]],
            "graph-chain.json": [
                ["python/base"],
                ["python/middle"],
                ["python/app"],
            ],
            "graph-canonical-edge-order.json": [
                ["python/base"],
                ["python/lib-a", "python/lib-b"],
                ["python/app"],
            ],
            "graph-multiple-components.json": [
                ["python/alpha", "python/gamma", "python/isolated"],
                ["python/beta", "python/delta"],
            ],
        }
        for filename, levels in expected_levels.items():
            with self.subTest(filename=filename):
                case = load_case(filename)
                self.assertEqual(
                    runner._expected_graph(case["input"]["options"]),
                    (case["expected"]["result"]["edges"], levels),
                )

        cycle = load_case("graph-cycle.json")
        self.assertIsNone(runner._expected_graph(cycle["input"]["options"]))
        runner.validate_case_document(cycle, **self._schema_args())

        extra_diagnostic = copy.deepcopy(cycle)
        extra_diagnostic["expected"]["diagnostics"].append(
            {"code": "GRAPH_OTHER_WARNING", "severity": "warning"}
        )
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(extra_diagnostic, **self._schema_args())
        self.assertEqual(raised.exception.code, "EXPECTED_GRAPH_CYCLE_INVALID")

        wide_names = [f"python/wide-{index}" for index in range(2000)]
        wide_edges = [
            [f"python/wide-{index}", f"python/wide-{index + 1}"]
            for index in range(1999)
        ]
        wide_edges.append(["python/wide-1999", "python/wide-0"])
        self.assertIsNone(
            runner._expected_graph({"packages": wide_names, "edges": wide_edges})
        )

        dishonest = load_case("graph-isolated.json")
        dishonest["expected"]["result"]["levels"] = []
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(dishonest, **self._schema_args())
        self.assertEqual(raised.exception.code, "EXPECTED_GRAPH_RESULT_INVALID")

    def test_test_trigger_selection_oracle_routes_before_legacy_diff(self) -> None:
        fixtures = [
            "test-trigger-selection-dev-cycle-outside-graph.json",
            "test-trigger-selection-empty.json",
            "test-trigger-selection-graph-cycle.json",
            "test-trigger-selection-one-hop.json",
            "test-trigger-selection-prerequisites-after-hop.json",
            "test-trigger-selection-unknown-relation.json",
        ]
        with mock.patch.object(
            runner,
            "_package_index",
            side_effect=AssertionError(
                "test-trigger package names must not enter legacy object-package validation"
            ),
        ) as legacy_index:
            for filename in fixtures:
                with self.subTest(filename=filename):
                    case = load_case(filename)
                    runner.validate_case_document(
                        case,
                        **self._schema_args(),
                    )
                    runner.assert_result_matches(
                        case,
                        case["expected"],
                        **self._result_schema_args(),
                    )
        legacy_index.assert_not_called()

        one_hop = load_case("test-trigger-selection-one-hop.json")
        self.assertEqual(
            runner._expected_test_trigger_selection(one_hop["input"]["options"]),
            (
                {"rust/emit"},
                {
                    "rust/app-lib",
                    "rust/builder",
                    "rust/emit",
                    "rust/emit-tests",
                    "rust/harness",
                },
                {"rust/base"},
            ),
        )

        for filename, diagnostic in (
            (
                "test-trigger-selection-graph-cycle.json",
                "TEST_TRIGGER_GRAPH_CYCLE",
            ),
            (
                "test-trigger-selection-unknown-relation.json",
                "TEST_TRIGGER_RELATION_UNKNOWN",
            ),
        ):
            with self.subTest(filename=filename):
                case = load_case(filename)
                self.assertEqual(
                    runner._expected_test_trigger_selection(
                        case["input"]["options"]
                    ),
                    diagnostic,
                )
                dishonest = copy.deepcopy(case)
                dishonest["expected"]["diagnostics"] = [
                    {"code": "TEST_TRIGGER_OTHER", "severity": "error"}
                ]
                with self.assertRaises(runner.ConformanceError) as raised:
                    runner.validate_case_document(
                        dishonest,
                        **self._schema_args(),
                    )
                self.assertEqual(
                    raised.exception.code,
                    "EXPECTED_TEST_TRIGGER_ERROR_INVALID",
                )

        dishonest_success = copy.deepcopy(one_hop)
        dishonest_success["expected"]["result"]["affected_packages"].append(
            "rust/harness-user"
        )
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(
                dishonest_success,
                **self._schema_args(),
            )
        self.assertEqual(
            raised.exception.code,
            "EXPECTED_TEST_TRIGGER_RESULT_INVALID",
        )

    def test_package_metadata_selection_keeps_metadata_local(self) -> None:
        # The package_local metadata variant: root changelog/capability
        # manifest/certificate/assurance report/evidence-data changes select
        # their package and its prerequisites but never its dependents.
        fixtures = sorted(CASES_ROOT.glob("package-metadata-selection-*.json"))
        self.assertEqual(
            [path.name for path in fixtures],
            [
                "package-metadata-selection-boundary-consumer.json",
                "package-metadata-selection-build-front.json",
                "package-metadata-selection-disallowed-types.json",
                "package-metadata-selection-local-only.json",
                "package-metadata-selection-lookalikes.json",
                "package-metadata-selection-source-propagates.json",
                "package-metadata-selection-strict-and-forced.json",
            ],
        )
        for path in fixtures:
            with self.subTest(path=path.name):
                case = load_case(path.name)
                self.assertEqual(
                    case["input"]["options"]["metadata_policy"], "package_local"
                )
                runner.validate_case_document(case, **self._schema_args())
                runner.assert_result_matches(
                    case,
                    case["expected"],
                    **self._result_schema_args(),
                )

        local_only = load_case("package-metadata-selection-local-only.json")
        options = local_only["input"]["options"]
        changed_paths = local_only["input"]["changed_paths"]
        self.assertEqual(
            runner._expected_diff_selection(options, changed_paths),
            ({"rust/meta"}, {"rust/meta"}, {"rust/pre"}),
        )
        # Without the policy the same paths are ordinary package-prefix
        # changes and reach the dependent, exactly as before.
        legacy = {k: v for k, v in options.items() if k != "metadata_policy"}
        self.assertEqual(
            runner._expected_diff_selection(legacy, changed_paths),
            ({"rust/meta"}, {"rust/dep", "rust/meta"}, {"rust/pre"}),
        )

        # An expectation that still propagates metadata is rejected.
        propagating = copy.deepcopy(local_only)
        propagating["expected"]["result"]["affected_packages"] = [
            "rust/dep",
            "rust/meta",
        ]
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(propagating, **self._schema_args())
        self.assertEqual(raised.exception.code, "EXPECTED_DIFF_RESULT_INVALID")

        # The policy is a closed constant, and only the variant schema allows it.
        for policy in ("propagate", "Package_Local", ""):
            with self.subTest(policy=policy):
                unknown = copy.deepcopy(local_only)
                unknown["input"]["options"]["metadata_policy"] = policy
                with self.assertRaises(runner.ConformanceError):
                    runner.validate_case_document(unknown, **self._schema_args())

        for relative, expected in (
            ("CHANGELOG.md", True),
            ("CHANGELOG.d/_meta.md", True),
            ("required_capabilities.json", True),
            ("effect_certificate.json", True),
            ("assurance_report.json", True),
            ("evidence/test-manifest.json", True),
            ("evidence/proofs/a.cnf", True),
            ("evidence/proofs/a.drat", True),
            ("BUILD", True),
            ("BUILD_linux", True),
            ("BUILD_mac", True),
            ("BUILD_mac_and_linux", True),
            ("BUILD_windows", True),
            ("nested/BUILD", False),
            ("BUILD.bak", False),
            ("BUILD_debug", False),
            ("BUILD_Windows", False),
            ("build", False),
            ("BUILD\\x", False),
            ("README.md", False),
            ("CHANGELOG.d/nested/a.md", False),
            ("CHANGELOG.d/run.sh", False),
            ("CHANGELOG.d/.md", False),
            ("evidence/run.sh", False),
            ("evidence/x.json.py", False),
            ("evidence/README.md", False),
            ("evidence//x.json", False),
            ("evidence/../x.json", False),
            ("x/evidence/y.json", False),
            ("x/CHANGELOG.d/y.md", False),
            ("sub/required_capabilities.json", False),
            ("changelog.md", False),
            ("", False),
            ("src/lib.rs", False),
            ("docs/README.md", False),
            ("readme.md", False),
            ("README.md.bak", False),
            ("CHANGELOG.d", False),
            ("CHANGELOG.d/", False),
            ("evidence", False),
            ("evidence.bindings", False),
            ("evidence\\x.json", False),
        ):
            with self.subTest(relative=relative):
                self.assertIs(runner._is_package_local_metadata(relative), expected)

    def test_cargo_manifest_snapshot_oracle_is_strict_and_bounded(self) -> None:
        fixtures = sorted(CASES_ROOT.glob("cargo-manifest-snapshot-*.json"))
        self.assertEqual(len(fixtures), 12)
        for path in fixtures:
            with self.subTest(path=path.name):
                case = load_case(path.name)
                runner.validate_case_document(case, **self._schema_args())
                runner.assert_result_matches(
                    case,
                    case["expected"],
                    **self._result_schema_args(),
                )

        self.assertEqual(
            runner._expected_cargo_manifest_snapshot(
                {
                    "profile": "rust_root",
                    "manifest_utf8": "#" * runner.CARGO_MANIFEST_MAX_BYTES,
                }
            ),
            [],
        )
        self.assertEqual(
            runner._expected_cargo_manifest_snapshot(
                {
                    "profile": "rust_root",
                    "manifest_utf8": "#" * (runner.CARGO_MANIFEST_MAX_BYTES + 1),
                }
            ),
            "CARGO_MANIFEST_TOO_LARGE",
        )
        at_line_limit = (
            "[dev-dependencies]\ncompiler = { path = \"../compiler\", features = [\n"
            + "\n".join(
                f'"x{index}",'
                for index in range(runner.CARGO_ENTRY_MAX_LINES - 2)
            )
            + "\n\"z\"] }\n"
        )
        self.assertIsInstance(
            runner._expected_cargo_manifest_snapshot(
                {"profile": "rust_root", "manifest_utf8": at_line_limit}
            ),
            list,
        )
        over_line_limit = at_line_limit.replace(
            '\n"z"] }\n', '\n"y",\n"z"] }\n'
        )
        self.assertEqual(
            runner._expected_cargo_manifest_snapshot(
                {"profile": "rust_root", "manifest_utf8": over_line_limit}
            ),
            "CARGO_ENTRY_LIMIT_EXCEEDED",
        )
        entry_prefix = 'compiler = { features = [\n"'
        entry_suffix = '"\n] }'
        entry_payload_bytes = runner.CARGO_ENTRY_MAX_BYTES - len(
            (entry_prefix + entry_suffix).encode("utf-8")
        )
        at_byte_limit = (
            "[dev-dependencies]\n"
            + entry_prefix
            + "a" * entry_payload_bytes
            + entry_suffix
            + "\n"
        )
        self.assertIsInstance(
            runner._expected_cargo_manifest_snapshot(
                {"profile": "rust_root", "manifest_utf8": at_byte_limit}
            ),
            list,
        )
        self.assertEqual(
            runner._expected_cargo_manifest_snapshot(
                {
                    "profile": "rust_root",
                    "manifest_utf8": at_byte_limit.replace(
                        'a"\n] }\n', 'aa"\n] }\n'
                    ),
                }
            ),
            "CARGO_ENTRY_LIMIT_EXCEEDED",
        )
        for manifest, error in (
            (
                "[dev-dependencies]\ncompiler\u00a0= { path = \"../compiler\" }\n",
                "CARGO_MANIFEST_SYNTAX_INVALID",
            ),
            (
                "target = { 'cfg(unix)' = { dependencies = { compiler = \"1\" } } }\n",
                "CARGO_MANIFEST_TABLE_UNSUPPORTED",
            ),
            (
                (
                    "target.'cfg(unix)' = { dev-dependencies = { "
                    "compiler = { path = '../compiler' } } }\n"
                ),
                "CARGO_MANIFEST_TABLE_UNSUPPORTED",
            ),
            (
                "[[dev-dependencies]\ncompiler = \"1\"\n",
                "CARGO_MANIFEST_SYNTAX_INVALID",
            ),
        ):
            with self.subTest(manifest=manifest):
                self.assertEqual(
                    runner._expected_cargo_manifest_snapshot(
                        {"profile": "rust_root", "manifest_utf8": manifest}
                    ),
                    error,
                )

        too_many_entries = "[dev-dependencies]\n" + "\n".join(
            f"dep{index} = \"1\"" for index in range(4097)
        )
        self.assertEqual(
            runner._expected_cargo_manifest_snapshot(
                {"profile": "rust_root", "manifest_utf8": too_many_entries}
            ),
            "CARGO_SNAPSHOT_LIMIT_EXCEEDED",
        )
        self.assertEqual(
            runner._expected_cargo_manifest_snapshot(
                {
                    "profile": "rust_root",
                    "manifest_utf8": "[dev-dependencies]\n"
                    + "a" * 257
                    + " = \"1\"\n",
                }
            ),
            "CARGO_MANIFEST_ENTRY_UNSUPPORTED",
        )
        oversized_target = "t" * 513
        self.assertEqual(
            runner._expected_cargo_manifest_snapshot(
                {
                    "profile": "rust_root",
                    "manifest_utf8": f"[patch.{oversized_target}]\ndep = \"1\"\n",
                }
            ),
            "CARGO_SNAPSHOT_LIMIT_EXCEEDED",
        )
        self.assertEqual(
            runner._expected_cargo_manifest_snapshot(
                {
                    "profile": "rust_root",
                    "manifest_utf8": "[dev-dependencies]\ncompiler = { features = [\""
                    + "f" * (runner.CARGO_ENTRY_MAX_BYTES + 1)
                    + "\"] }\n",
                }
            ),
            "CARGO_MANIFEST_FIELD_UNSUPPORTED",
        )
        deep_manifest = (
            "x = "
            + "{ a = " * (runner.CARGO_STRUCTURE_MAX_DEPTH + 1)
            + "1"
            + " }" * (runner.CARGO_STRUCTURE_MAX_DEPTH + 1)
            + "\n"
        )
        self.assertEqual(
            runner._expected_cargo_manifest_snapshot(
                {"profile": "rust_root", "manifest_utf8": deep_manifest}
            ),
            "CARGO_MANIFEST_TABLE_UNSUPPORTED",
        )
        self.assertEqual(
            runner._expected_cargo_manifest_snapshot(
                {
                    "profile": "rust_root",
                    "manifest_utf8": "[package.metadata]\ndependencies.note = \"x\"\n",
                }
            ),
            [],
        )

        dishonest = load_case("cargo-manifest-snapshot-rust-root.json")
        dishonest["expected"]["result"]["entries"].reverse()
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(dishonest, **self._schema_args())
        self.assertEqual(
            raised.exception.code,
            "EXPECTED_CARGO_MANIFEST_SNAPSHOT_INVALID",
        )

        authority = load_case("cargo-manifest-snapshot-rust-root.json")
        authority["workspace"]["files"] = [
            {"path": "Cargo.toml", "content_utf8": "[dev-dependencies]\n"}
        ]
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(authority, **self._schema_args())
        self.assertEqual(raised.exception.code, "CASE_CARGO_MANIFEST_AUTHORITY")

    def test_diff_unknown_path_error_is_checked_by_the_independent_oracle(self) -> None:
        case = load_case("diff-selection-unknown-error.json")
        runner.validate_case_document(case, **self._schema_args())

        dishonest = copy.deepcopy(case)
        dishonest["expected"]["diagnostics"] = [
            {"code": "DIFF_OTHER_ERROR", "severity": "error"}
        ]
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(dishonest, **self._schema_args())
        self.assertEqual(raised.exception.code, "EXPECTED_DIFF_UNKNOWN_PATH_INVALID")

    def test_diff_package_prefix_and_forced_package_closure(self) -> None:
        expectations = {
            "diff-selection-package-prefix.json": (
                {"java/exact", "java/nested"},
                {"java/exact", "java/nested"},
                set(),
            ),
            "diff-selection-forced-package.json": (
                {"python/lib"},
                {"python/app", "python/lib"},
                {"python/base"},
            ),
        }
        for filename, expected in expectations.items():
            with self.subTest(filename=filename):
                case = load_case(filename)
                self.assertEqual(
                    runner._expected_diff_selection(
                        case["input"]["options"],
                        case["input"]["changed_paths"],
                    ),
                    expected,
                )
                runner.validate_case_document(case, **self._schema_args())

        forced = load_case("diff-selection-forced-package.json")
        forced["input"]["changed_paths"] = ["outside/repository.txt"]
        self.assertEqual(
            runner._expected_diff_selection(
                forced["input"]["options"],
                forced["input"]["changed_paths"],
            ),
            "DIFF_UNKNOWN_PATH",
        )

    def test_ci_gate_selection_shared_pattern_counts_once_at_limit(self) -> None:
        case = load_case("ci-gate-selection-shared-pattern-at-limit.json")
        options = case["input"]["options"]
        gates = options["registry"]["gates"]
        references = [pattern for gate in gates for pattern in gate["paths"]]
        distinct = set(references)
        path_factor = sum(len(path) + 1 for path in options["changed_files"])

        self.assertEqual([len(gate["paths"]) for gate in gates], [10, 11])
        self.assertEqual(len(references), 21)
        self.assertEqual(len(distinct), 20)
        self.assertEqual(path_factor, 5_000)
        self.assertEqual(
            sum(len(pattern) + 1 for pattern in distinct) * path_factor, 50_000_000
        )
        self.assertEqual(
            sum(len(pattern) + 1 for pattern in references) * path_factor, 52_500_000
        )
        self.assertEqual(
            case["expected"]["result"]["gates"],
            [
                {
                    "id": "bounded-job-a",
                    "required": True,
                    "output_name": "run_bounded_job_a",
                },
                {
                    "id": "bounded-job-b",
                    "required": False,
                    "output_name": "run_bounded_job_b",
                },
            ],
        )

        with mock.patch(
            "build_tool_conformance._portable_glob_matches",
            wraps=runner._portable_glob_matches,
        ) as matcher:
            runner.validate_case_document(case, **self._schema_args())
        self.assertEqual(matcher.call_count, 111)

    def test_ci_gate_selection_match_work_ceiling(self) -> None:
        at_limit = load_case("ci-gate-selection-match-work-at-limit.json")
        over_limit = load_case("ci-gate-selection-match-work-over-limit.json")
        gates = at_limit["input"]["options"]["registry"]["gates"]
        changed_files = at_limit["input"]["options"]["changed_files"]

        pattern_factor = sum(
            len(pattern) + 1 for gate in gates for pattern in gate["paths"]
        )
        path_factor = sum(len(path) + 1 for path in changed_files)
        self.assertEqual(pattern_factor, 10_000)
        self.assertEqual(path_factor, 5_000)
        self.assertEqual(len(gates), 2)
        self.assertEqual([len(gate["paths"]) for gate in gates], [10, 10])
        self.assertEqual(len(changed_files), 10)
        self.assertTrue(
            any("😀" in pattern for gate in gates for pattern in gate["paths"])
        )
        self.assertTrue(
            all(
                runner._ci_gate_literal_segment_bounds(pattern)[3] == 0
                for gate in gates
                for pattern in gate["paths"]
            )
        )
        self.assertTrue(any("😀" in path for path in changed_files))
        self.assertEqual(
            pattern_factor * path_factor,
            runner.MAX_CI_GATE_SELECTION_MATCH_WORK,
        )

        over_factor = sum(
            len(path) + 1
            for path in over_limit["input"]["options"]["changed_files"]
        )
        self.assertEqual(pattern_factor * over_factor, 50_010_000)

        with mock.patch(
            "build_tool_conformance._portable_glob_matches",
            wraps=runner._portable_glob_matches,
        ) as matcher:
            runner.validate_case_document(at_limit, **self._schema_args())
        self.assertEqual(matcher.call_count, 101)

        with mock.patch(
            "build_tool_conformance._portable_glob_matches",
            side_effect=AssertionError("matcher must not run over the ceiling"),
        ) as matcher:
            runner.validate_case_document(over_limit, **self._schema_args())
        matcher.assert_not_called()

        package_shortcut = copy.deepcopy(over_limit)
        package_shortcut["input"]["options"]["registry"]["gates"][0][
            "packages"
        ] = ["rust/affected"]
        package_shortcut["input"]["options"]["affected_packages"] = [
            "rust/affected"
        ]
        with mock.patch(
            "build_tool_conformance._portable_glob_matches",
            side_effect=AssertionError("preflight must precede package matching"),
        ) as matcher:
            runner.validate_case_document(package_shortcut, **self._schema_args())
        matcher.assert_not_called()

        for field, value in (
            ("force", True),
            ("affected_packages", None),
            ("changed_files", None),
            ("changed_files", [".github/workflows/ci.yml"]),
        ):
            with self.subTest(field=field, value=value):
                bypass = copy.deepcopy(over_limit)
                bypass["input"]["options"][field] = value
                bypass["expected"] = copy.deepcopy(at_limit["expected"])
                bypass["expected"]["case_id"] = bypass["id"]
                for expected_gate in bypass["expected"]["result"]["gates"]:
                    expected_gate["required"] = True
                with mock.patch(
                    "build_tool_conformance._portable_glob_matches",
                    side_effect=AssertionError("run-all paths must bypass matching"),
                ) as matcher:
                    runner.validate_case_document(bypass, **self._schema_args())
                matcher.assert_not_called()

        invalid_glob = copy.deepcopy(over_limit)
        invalid_glob["input"]["options"]["registry"]["gates"][0]["paths"][0] = (
            "[z-a]"
        )
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(invalid_glob, **self._schema_args())
        self.assertEqual(raised.exception.code, "CASE_CI_GATE_GLOB_UNSAFE")

        duplicate = copy.deepcopy(over_limit)
        duplicate["input"]["options"]["registry"]["gates"].append(
            copy.deepcopy(duplicate["input"]["options"]["registry"]["gates"][0])
        )
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(duplicate, **self._schema_args())
        self.assertEqual(raised.exception.code, "CASE_CI_GATE_DUPLICATE")

        output_collision = copy.deepcopy(over_limit)
        colliding_gate = copy.deepcopy(
            output_collision["input"]["options"]["registry"]["gates"][0]
        )
        colliding_gate["id"] = "bounded_job_a"
        output_collision["input"]["options"]["registry"]["gates"].append(
            colliding_gate
        )
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(output_collision, **self._schema_args())
        self.assertEqual(raised.exception.code, "CASE_CI_GATE_OUTPUT_COLLISION")

    def test_ci_gate_selection_literal_bounds_keep_sharded_diffs_selective(
        self,
    ) -> None:
        for pattern, path in (
            ("**/dune-workspace", "dune-workspace"),
            ("**/dune-workspace", "nested/dune-workspace"),
            ("code/packages/*/tool/**", "code/packages/rust/tool/src/lib.rs"),
        ):
            bounds = runner._ci_gate_literal_segment_bounds(pattern)
            self.assertTrue(runner._portable_glob_matches(pattern, path))
            self.assertTrue(runner._ci_gate_literal_bounds_allow(bounds, path))

        changed = [
            "code/learning/human-languages/"
            f"track-{index % 23}/curriculum-membership.d/{index:05d}-owner.json"
            for index in range(10_751)
        ]
        options = {
            "registry": {
                "schema_version": 1,
                "gates": [
                    {
                        "id": "fixtures",
                        "scope": "job",
                        "description": "Fixture consumer.",
                        "packages": [],
                        "paths": ["code/fixtures/**", "**/dune-workspace"],
                    }
                ],
            },
            "affected_packages": [],
            "changed_files": changed,
            "force": False,
        }
        with mock.patch(
            "build_tool_conformance._portable_glob_matches",
            wraps=runner._portable_glob_matches,
        ) as matcher:
            verdicts = runner._expected_ci_gate_selection(options)
        self.assertEqual(
            verdicts,
            [
                {
                    "id": "fixtures",
                    "required": False,
                    "output_name": "run_fixtures",
                }
            ],
        )
        matcher.assert_not_called()

    def test_ci_gate_selection_oracle_rejects_wrong_limit_outcomes(self) -> None:
        success = load_case("ci-gate-selection-unrelated.json")
        dishonest_success = copy.deepcopy(success)
        dishonest_success["expected"] = {
            "schema_version": 1,
            "case_id": success["id"],
            "domain": "ci_gate_selection",
            "outcome": "error",
            "result": {},
            "diagnostics": [
                {"code": "CI_GATE_MATCH_LIMIT_EXCEEDED", "severity": "error"}
            ],
        }
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(dishonest_success, **self._schema_args())
        self.assertEqual(
            raised.exception.code,
            "EXPECTED_CI_GATE_SELECTION_MISMATCH",
        )

        over_limit = load_case("ci-gate-selection-match-work-over-limit.json")
        for mutation in ("wrong-code", "warning", "nonempty-result", "ok"):
            with self.subTest(mutation=mutation):
                dishonest = copy.deepcopy(over_limit)
                if mutation == "wrong-code":
                    dishonest["expected"]["diagnostics"][0]["code"] = "OTHER"
                elif mutation == "warning":
                    dishonest["expected"]["diagnostics"][0]["severity"] = "warning"
                elif mutation == "nonempty-result":
                    dishonest["expected"]["result"] = {"gates": []}
                else:
                    dishonest["expected"] = copy.deepcopy(success["expected"])
                    dishonest["expected"]["case_id"] = dishonest["id"]
                with self.assertRaises(runner.ConformanceError) as raised:
                    runner.validate_case_document(
                        dishonest,
                        **self._schema_args(),
                    )
                expected_code = (
                    "EXPECTED_PURE_SCHEMA_INVALID"
                    if mutation == "nonempty-result"
                    else "EXPECTED_CI_GATE_MATCH_LIMIT_INVALID"
                )
                self.assertEqual(raised.exception.code, expected_code)

        bad_result = copy.deepcopy(over_limit["expected"])
        bad_result["diagnostics"][0]["code"] = "OTHER"
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.assert_result_matches(
                over_limit,
                bad_result,
                **self._result_schema_args(),
            )
        self.assertEqual(raised.exception.code, "RESULT_CI_GATE_MATCH_LIMIT_INVALID")

    def test_diff_selection_match_work_ceiling(self) -> None:
        at_limit = load_case("diff-selection-match-work-at-limit.json")
        over_limit = load_case("diff-selection-match-work-over-limit.json")
        package = at_limit["input"]["options"]["packages"][0]
        relative_paths = [
            path.removeprefix("p/")
            for path in at_limit["input"]["changed_paths"]
            if path.startswith("p/")
            and path.rsplit("/", 1)[-1] not in runner.ORPHAN_BUILD_NAMES
        ]

        self.assertEqual(
            sum(len(pattern) + 1 for pattern in package["source_globs"]),
            10_000,
        )
        self.assertEqual(len(package["source_globs"]), 21)
        self.assertEqual(len(relative_paths), 10)
        self.assertTrue(any("😀" in value for value in package["source_globs"]))
        self.assertTrue(any("😀" in value for value in relative_paths))
        self.assertEqual(
            sum(len(path) + 1 for path in relative_paths) * 10_000,
            runner.MAX_DIFF_SELECTION_MATCH_WORK,
        )

        with mock.patch(
            "build_tool_conformance._portable_glob_matches",
            wraps=runner._portable_glob_matches,
        ) as matcher:
            runner.validate_case_document(at_limit, **self._schema_args())
        self.assertGreater(matcher.call_count, 0)

        for case in (over_limit, copy.deepcopy(over_limit)):
            if case is not over_limit:
                case["input"]["options"]["packages"][0]["source_globs"][0] = "*"
            with mock.patch(
                "build_tool_conformance._portable_glob_matches",
                side_effect=AssertionError("matcher must not run over the ceiling"),
            ) as matcher:
                runner.validate_case_document(case, **self._schema_args())
            matcher.assert_not_called()

        for charged_path in ("p", "p/nested/BUILD.bak"):
            charged = copy.deepcopy(at_limit)
            charged["input"]["changed_paths"].append(charged_path)
            charged["expected"] = copy.deepcopy(over_limit["expected"])
            charged["expected"]["case_id"] = charged["id"]
            with mock.patch(
                "build_tool_conformance._portable_glob_matches",
                side_effect=AssertionError(
                    "root and near-BUILD paths must be charged before matching"
                ),
            ) as matcher:
                runner.validate_case_document(charged, **self._schema_args())
            matcher.assert_not_called()

        unknown_too = copy.deepcopy(over_limit)
        unknown_too["input"]["changed_paths"].append("outside/unknown.txt")
        with mock.patch(
            "build_tool_conformance._portable_glob_matches",
            side_effect=AssertionError("match limit must precede unknown policy"),
        ) as matcher:
            runner.validate_case_document(unknown_too, **self._schema_args())
        matcher.assert_not_called()

        invalid_glob = copy.deepcopy(over_limit)
        invalid_glob["input"]["options"]["packages"][0]["source_globs"][0] = "a."
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(invalid_glob, **self._schema_args())
        self.assertEqual(raised.exception.code, "CASE_NESTED_GLOB_UNSAFE")

        invalid_boundary = copy.deepcopy(over_limit)
        invalid_boundary["input"]["options"]["boundary_sha256"] = "0" * 64
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(invalid_boundary, **self._schema_args())
        self.assertEqual(
            raised.exception.code,
            "CASE_REPOSITORY_SOURCE_BOUNDARY_DIGEST_MISMATCH",
        )

    def test_diff_selection_oracle_rejects_wrong_outcomes(self) -> None:
        success = load_case("diff-selection-transitive.json")
        dishonest_expected = copy.deepcopy(success)
        dishonest_expected["expected"] = {
            "schema_version": 1,
            "case_id": success["id"],
            "domain": "diff_selection",
            "outcome": "error",
            "result": {},
            "diagnostics": [{"code": "DIFF_OTHER_ERROR", "severity": "error"}],
        }
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(
                dishonest_expected,
                **self._schema_args(),
            )
        self.assertEqual(raised.exception.code, "EXPECTED_DIFF_OUTCOME_INVALID")

        with self.assertRaises(runner.ConformanceError) as raised:
            runner.assert_result_matches(
                success,
                dishonest_expected["expected"],
                **self._result_schema_args(),
            )
        self.assertEqual(raised.exception.code, "RESULT_DIFF_OUTCOME_INVALID")

        over_limit = load_case("diff-selection-match-work-over-limit.json")
        wrong_limit_error = copy.deepcopy(over_limit["expected"])
        wrong_limit_error["diagnostics"] = [
            {"code": "DIFF_UNKNOWN_PATH", "severity": "error"}
        ]
        dishonest_limit = copy.deepcopy(over_limit)
        dishonest_limit["expected"] = wrong_limit_error
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(dishonest_limit, **self._schema_args())
        self.assertEqual(
            raised.exception.code,
            "EXPECTED_DIFF_MATCH_LIMIT_INVALID",
        )
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.assert_result_matches(
                over_limit,
                wrong_limit_error,
                **self._result_schema_args(),
            )
        self.assertEqual(raised.exception.code, "RESULT_DIFF_MATCH_LIMIT_INVALID")

        warning_limit = copy.deepcopy(over_limit)
        warning_limit["expected"]["diagnostics"][0]["severity"] = "warning"
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(warning_limit, **self._schema_args())
        self.assertEqual(
            raised.exception.code,
            "EXPECTED_DIFF_MATCH_LIMIT_INVALID",
        )

    def test_semantics_reject_unknown_references_and_bad_oracles(self) -> None:
        pure_schema = runner.load_document(FIXTURE_ROOT / "pure-domains.schema.json")
        schema_args = {
            "case_schema": runner.load_document(FIXTURE_ROOT / "schema.json"),
            "result_schema": runner.load_document(FIXTURE_ROOT / "result.schema.json"),
            "plan_schema": runner.load_document(
                runner.REPO_ROOT / "code/specs/schemas/build-plan-v1.schema.json"
            ),
            "pure_domain_schema": pure_schema,
            "source_input_registry": runner.load_document(
                FIXTURE_ROOT / "language-source-input-registry.json"
            ),
            "repository_source_input_boundary": runner.load_document(
                FIXTURE_ROOT / "repository-source-input-boundary.json"
            ),
        }

        unknown_edge = load_case("diff-selection-transitive.json")
        unknown_edge["input"]["options"]["edges"][0][0] = "python/missing"
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(unknown_edge, **schema_args)
        self.assertEqual(raised.exception.code, "CASE_EDGE_UNKNOWN")

        hashing = load_case("hashing-cache-corrupt.json")
        hashing["expected"]["result"]["package_digest"] = "0" * 64
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(hashing, **schema_args)
        self.assertEqual(raised.exception.code, "EXPECTED_HASH_MISMATCH")

        source_collection = load_case("source-collection-extension.json")
        source_collection["expected"]["result"]["files"][0]["digest"] = "0" * 64
        with self.assertRaises(runner.ConformanceError) as raised:
            runner.validate_case_document(source_collection, **schema_args)
        self.assertEqual(
            raised.exception.code,
            "EXPECTED_SOURCE_COLLECTION_MISMATCH",
        )

        mutations = (
            (
                "starlark-structured-context.json",
                lambda result: result["result"]["targets"][0][
                    "rendered_commands"
                ].__setitem__(0, "wrong"),
                "RESULT_STARLARK_RENDER_MISMATCH",
            ),
            (
                "sharding-prerequisite-closed.json",
                lambda result: result["result"]["shards"][0].__setitem__(
                    "estimated_cost", 10
                ),
                "RESULT_SHARD_MISMATCH",
            ),
            (
                "validation-missing-build.json",
                lambda result: result["result"].__setitem__("diagnostic_codes", []),
                "RESULT_VALIDATION_INCONSISTENT",
            ),
            (
                "toolchain-detection-shared.json",
                lambda result: result["result"]["toolchains"].__setitem__(
                    "ocaml", True
                ),
                "RESULT_TOOLCHAIN_MISMATCH",
            ),
            (
                "cli-dry-run-success.json",
                lambda result: result["result"].__setitem__("exit_code", 1),
                "RESULT_CLI_EXIT_MISMATCH",
            ),
            (
                "cli-explicit-options-success.json",
                lambda result: result["result"]["parsed"].__setitem__("jobs", 7),
                "RESULT_CLI_PARSE_MISMATCH",
            ),
            (
                "cli-dry-run-success.json",
                lambda result: result["diagnostics"].append(
                    {"code": "CLI_USAGE_INVALID", "severity": "error"}
                ),
                "RESULT_CLI_DIAGNOSTIC_MISMATCH",
            ),
        )
        for filename, mutate, code in mutations:
            with self.subTest(filename=filename):
                case = load_case(filename)
                actual = copy.deepcopy(case["expected"])
                mutate(actual)
                with self.assertRaises(runner.ConformanceError) as raised:
                    runner.assert_result_matches(
                        case,
                        actual,
                        pure_domain_schema=pure_schema,
                    )
                self.assertEqual(raised.exception.code, code)

    def test_nested_paths_and_pure_authority_are_rejected(self) -> None:
        schema_args = {
            "case_schema": runner.load_document(FIXTURE_ROOT / "schema.json"),
            "result_schema": runner.load_document(FIXTURE_ROOT / "result.schema.json"),
            "plan_schema": runner.load_document(
                runner.REPO_ROOT / "code/specs/schemas/build-plan-v1.schema.json"
            ),
            "pure_domain_schema": runner.load_document(
                FIXTURE_ROOT / "pure-domains.schema.json"
            ),
        }
        mutations = (
            (
                "diff-selection-transitive.json",
                lambda case: case["input"]["options"]["packages"][0].__setitem__(
                    "rel_path", "code/packages/python/NUL"
                ),
                "CASE_NESTED_PATH_UNSAFE",
            ),
            (
                "hashing-cache-hit.json",
                lambda case: case["input"]["options"]["include_paths"].append(
                    "code/packages/python/demo/host-only"
                ),
                "CASE_HASH_PATH_UNKNOWN",
            ),
            (
                "starlark-structured-context.json",
                lambda case: case["input"]["options"].__setitem__(
                    "entrypoint", "code/packages/python/demo/missing.star"
                ),
                "CASE_STARLARK_ENTRYPOINT_MISSING",
            ),
            (
                "hashing-cache-hit.json",
                lambda case: case["workspace"]["files"][0].__setitem__(
                    "executable", True
                ),
                "CASE_PURE_AUTHORITY",
            ),
            (
                "source-collection-extension.json",
                lambda case: case["input"]["options"]["candidates"].append(
                    copy.deepcopy(case["input"]["options"]["candidates"][0])
                ),
                "CASE_SOURCE_CANDIDATE_DUPLICATE",
            ),
            (
                "source-collection-extension.json",
                lambda case: case["input"]["options"]["candidates"].append(
                    {
                        "path": "src/MAIN.ml",
                        "kind": "file",
                        "content_hex": "00",
                    }
                ),
                "CASE_SOURCE_CANDIDATE_DUPLICATE",
            ),
            (
                "source-collection-extension.json",
                lambda case: case["input"]["options"]["candidates"].append(
                    {
                        "path": "src/safe\u202efile.ml",
                        "kind": "file",
                        "content_hex": "00",
                    }
                ),
                "CASE_SOURCE_PATH_UNSAFE",
            ),
            (
                "source-collection-extension.json",
                lambda case: case["input"]["options"]["candidates"].append(
                    {"path": "src", "kind": "file", "content_hex": "00"}
                ),
                "CASE_SOURCE_CANDIDATE_COLLISION",
            ),
        )
        for filename, mutate, code in mutations:
            with self.subTest(filename=filename, code=code):
                case = load_case(filename)
                mutate(case)
                with self.assertRaises(runner.ConformanceError) as raised:
                    runner.validate_case_document(case, **schema_args)
                self.assertEqual(raised.exception.code, code)

    def test_pure_domain_set_order_is_canonicalized(self) -> None:
        diff = load_case("diff-selection-transitive.json")
        actual = copy.deepcopy(diff["expected"])
        actual["result"]["affected_packages"].reverse()
        self.assertEqual(runner.assert_result_matches(diff, actual), diff["expected"])

        shard = load_case("sharding-prerequisite-closed.json")
        actual = copy.deepcopy(shard["expected"])
        actual["result"]["shards"].reverse()
        actual["result"]["shards"][0]["package_names"].reverse()
        actual["result"]["shards"][0]["toolchains"].reverse()
        self.assertEqual(
            runner.assert_result_matches(shard, actual),
            shard["expected"],
        )

        source_collection = load_case("source-collection-extension.json")
        actual = copy.deepcopy(source_collection["expected"])
        actual["result"]["files"].reverse()
        self.assertEqual(
            runner.assert_result_matches(source_collection, actual),
            source_collection["expected"],
        )

    def test_pure_domain_validation_has_no_host_side_effects(self) -> None:
        pure_schema = runner.load_document(FIXTURE_ROOT / "pure-domains.schema.json")
        pure_domains = set(pure_schema["$defs"]["pure_domain"]["enum"])
        schema_args = {
            "case_schema": runner.load_document(FIXTURE_ROOT / "schema.json"),
            "result_schema": runner.load_document(FIXTURE_ROOT / "result.schema.json"),
            "plan_schema": runner.load_document(
                runner.REPO_ROOT / "code/specs/schemas/build-plan-v1.schema.json"
            ),
            "pure_domain_schema": pure_schema,
            "source_input_registry": runner.load_document(
                FIXTURE_ROOT / "language-source-input-registry.json"
            ),
            "repository_source_input_boundary": runner.load_document(
                FIXTURE_ROOT / "repository-source-input-boundary.json"
            ),
        }
        cases = [
            runner.load_document(path)
            for path in sorted(CASES_ROOT.glob("*.json"))
            if runner.load_document(path)["domain"] in pure_domains
        ]
        guarded_os = mock.Mock(wraps=os)

        with (
            mock.patch.object(tempfile, "TemporaryDirectory") as temporary,
            mock.patch.object(subprocess, "run") as process,
            mock.patch.object(subprocess, "Popen") as popen,
            mock.patch.object(runner, "os", guarded_os),
            mock.patch.object(os, "system") as system,
            mock.patch.object(os, "chmod") as chmod,
            mock.patch("urllib.request.urlopen") as retrieve,
            mock.patch("socket.socket") as network_socket,
            mock.patch("builtins.open") as file_open,
        ):
            for case in cases:
                runner.validate_case_document(case, **schema_args)

        temporary.assert_not_called()
        process.assert_not_called()
        popen.assert_not_called()
        guarded_os.getcwd.assert_not_called()
        guarded_os.cpu_count.assert_not_called()
        guarded_os.getenv.assert_not_called()
        self.assertEqual(guarded_os.environ.mock_calls, [])
        system.assert_not_called()
        chmod.assert_not_called()
        retrieve.assert_not_called()
        network_socket.assert_not_called()
        file_open.assert_not_called()


class CommandLineTests(unittest.TestCase):
    def test_validate_corpus_prints_a_machine_readable_summary(self) -> None:
        stdout = io.StringIO()
        with redirect_stdout(stdout):
            exit_code = runner.main(
                ["validate-corpus", "--fixture-root", str(FIXTURE_ROOT)]
            )

        self.assertEqual(exit_code, 0)
        summary = json.loads(stdout.getvalue())
        # This second pin covers the CLI machine-readable summary path.
        self.assertEqual(summary["case_count"], 209)

    def test_validate_result_reports_match_and_rejects_execution_override(self) -> None:
        case_path = CASES_ROOT / "graph-diamond.json"
        case = load_case(case_path.name)
        with tempfile.TemporaryDirectory() as directory:
            result_path = Path(directory) / "result.json"
            result_path.write_text(
                json.dumps(case["expected"]),
                encoding="utf-8",
            )
            stdout = io.StringIO()
            with redirect_stdout(stdout):
                exit_code = runner.main(
                    [
                        "validate-result",
                        "--case",
                        str(case_path),
                        "--result",
                        str(result_path),
                    ]
                )
            self.assertEqual(exit_code, 0)
            result = json.loads(stdout.getvalue())
            self.assertEqual(result["status"], "matched")
            self.assertEqual(result["conformance_status"], "pass")

        stderr = io.StringIO()
        with redirect_stderr(stderr):
            exit_code = runner.main(["validate-corpus", "--allow-execution"])
        self.assertEqual(exit_code, 2)

    def test_result_mismatch_is_a_conformance_exit_not_an_input_exit(self) -> None:
        case_path = CASES_ROOT / "graph-diamond.json"
        case = load_case(case_path.name)
        mismatch = copy.deepcopy(case["expected"])
        mismatch["result"]["edges"][0] = [
            "python/pkg-a",
            "python/pkg-b",
        ]
        with tempfile.TemporaryDirectory() as directory:
            result_path = Path(directory) / "result.json"
            result_path.write_text(json.dumps(mismatch), encoding="utf-8")
            stderr = io.StringIO()
            with redirect_stderr(stderr):
                exit_code = runner.main(
                    [
                        "validate-result",
                        "--case",
                        str(case_path),
                        "--result",
                        str(result_path),
                    ]
                )
        self.assertEqual(exit_code, 1)
        self.assertEqual(
            json.loads(stderr.getvalue())["code"],
            "RESULT_GRAPH_RESULT_INVALID",
        )

    def test_pure_semantic_mismatch_is_a_conformance_exit(self) -> None:
        case_path = CASES_ROOT / "hashing-cache-hit.json"
        case = load_case(case_path.name)
        mismatch = copy.deepcopy(case["expected"])
        mismatch["result"]["package_digest"] = "0" * 64
        with tempfile.TemporaryDirectory() as directory:
            result_path = Path(directory) / "result.json"
            result_path.write_text(json.dumps(mismatch), encoding="utf-8")
            stderr = io.StringIO()
            with redirect_stderr(stderr):
                exit_code = runner.main(
                    [
                        "validate-result",
                        "--case",
                        str(case_path),
                        "--result",
                        str(result_path),
                    ]
                )
        self.assertEqual(exit_code, 1)
        self.assertEqual(
            json.loads(stderr.getvalue())["code"],
            "RESULT_HASH_MISMATCH",
        )

    def test_matching_unsupported_result_is_never_reported_as_passing(self) -> None:
        case = load_case("discovery-simple.json")
        case["id"] = "discovery/unsupported"
        case["expected"] = {
            "schema_version": 1,
            "case_id": "discovery/unsupported",
            "domain": "discovery",
            "outcome": "unsupported",
            "result": {},
            "diagnostics": [
                {
                    "code": "DISCOVERY_UNSUPPORTED",
                    "severity": "error",
                }
            ],
        }
        with tempfile.TemporaryDirectory() as directory:
            case_path = Path(directory) / "case.json"
            result_path = Path(directory) / "result.json"
            case_path.write_text(json.dumps(case), encoding="utf-8")
            result_path.write_text(
                json.dumps(case["expected"]),
                encoding="utf-8",
            )
            stdout = io.StringIO()
            with redirect_stdout(stdout):
                exit_code = runner.main(
                    [
                        "validate-result",
                        "--case",
                        str(case_path),
                        "--result",
                        str(result_path),
                    ]
                )
        result = json.loads(stdout.getvalue())
        self.assertEqual(exit_code, 1)
        self.assertEqual(result["status"], "matched")
        self.assertEqual(result["conformance_status"], "non-passing")
        self.assertEqual(result["outcome"], "unsupported")


if __name__ == "__main__":
    unittest.main()
