from __future__ import annotations

import copy
import hashlib
import io
import json
import re
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest import mock

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
REPO_ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(SCRIPTS_DIR))

import ocaml_toolchain_lock as toolchain


class OcamlToolchainRepositoryTests(unittest.TestCase):
    def test_checked_in_contract_is_valid(self) -> None:
        manifest = toolchain.validate_repository(REPO_ROOT)

        self.assertEqual(1, manifest["schema_version"])
        self.assertEqual(
            {"linux-x64", "macos-arm64", "windows-x64"},
            set(manifest["targets"]),
        )

    def test_fixture_inputs_are_byte_identical(self) -> None:
        library = (
            REPO_ROOT
            / "code/specs/fixtures/scaffold-generator/ocaml-library"
            / "coding-adventures-my-pkg.opam"
        )
        program = (
            REPO_ROOT
            / "code/specs/fixtures/scaffold-generator/ocaml-program"
            / "coding-adventures-my-pkg.opam"
        )

        self.assertEqual(library.read_bytes(), program.read_bytes())

    def test_local_package_pins_require_scoped_source_flags(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            repo_root = Path(directory)
            package_root = repo_root / "code/packages/ocaml/dependent"
            package_root.mkdir(parents=True)
            build_file = package_root / "BUILD"
            build_file.write_text(
                "opam pin add --no-action -y dependency ../dependency\n",
                encoding="utf-8",
            )

            with self.assertRaisesRegex(
                toolchain.ContractError, "local opam pin omits required flags"
            ):
                toolchain._validate_local_package_pins(repo_root)

            build_file.write_text(
                "opam pin add --no-action --working-dir --no-checksums -y "
                "dependency ../dependency\n",
                encoding="utf-8",
            )
            toolchain._validate_local_package_pins(repo_root)

            build_file.write_text(
                "opam pin add --no-action --working-dir -y dependency ../dependency\n",
                encoding="utf-8",
            )
            with self.assertRaisesRegex(
                toolchain.ContractError, "local opam pin omits required flags"
            ):
                toolchain._validate_local_package_pins(repo_root)

            build_file.write_text(
                "opam pin add --no-action --working-directory -y dependency "
                "../dependency\n",
                encoding="utf-8",
            )
            with self.assertRaisesRegex(
                toolchain.ContractError, "local opam pin omits required flags"
            ):
                toolchain._validate_local_package_pins(repo_root)

            build_file.write_text(
                "opam pin add --no-action -y dependency https://example.invalid/repo.git\n",
                encoding="utf-8",
            )
            toolchain._validate_local_package_pins(repo_root)

            program_root = repo_root / "code/programs/ocaml/dependent"
            program_root.mkdir(parents=True)
            build_windows = program_root / "BUILD_windows"
            build_windows.write_text(
                "  opam pin add --no-action -y dependency ..\\dependency\n",
                encoding="utf-8",
            )
            with self.assertRaisesRegex(
                toolchain.ContractError, "local opam pin omits required flags"
            ):
                toolchain._validate_local_package_pins(repo_root)

    def test_workflow_uses_closed_matrix_and_pinned_identities(self) -> None:
        manifest = toolchain.load_manifest(REPO_ROOT)
        workflow = (REPO_ROOT / ".github/workflows/build-ocaml.yml").read_text(
            encoding="utf-8"
        )

        toolchain.validate_workflow_text(manifest, workflow)
        self.assertNotIn("continue-on-error:", workflow)
        self.assertNotIn("|| true", workflow)
        self.assertNotIn("secrets.", workflow)


class OcamlGenericCiWorkflowTests(unittest.TestCase):
    def setUp(self) -> None:
        self.manifest = toolchain.load_manifest(REPO_ROOT)
        self.workflow = (REPO_ROOT / ".github/workflows/ci.yml").read_text(
            encoding="utf-8"
        )

    def mutate(self, old: str, new: str, *, count: int = 1) -> str:
        self.assertGreaterEqual(self.workflow.count(old), count)
        return self.workflow.replace(old, new, count)

    def mutate_last(self, old: str, new: str) -> str:
        position = self.workflow.rfind(old)
        self.assertGreaterEqual(position, 0)
        return self.workflow[:position] + new + self.workflow[position + len(old) :]

    def mutate_job_step(
        self, workflow: str, job_name: str, step_name: str, old: str, new: str
    ) -> str:
        """Change one literal only inside its owning named workflow step."""

        lines = workflow.splitlines(keepends=True)
        offsets: list[int] = []
        offset = 0
        for line in lines:
            offsets.append(offset)
            offset += len(line)

        jobs_index = next(
            (
                index
                for index, line in enumerate(lines)
                if line.rstrip("\r\n") == "jobs:"
            ),
            -1,
        )
        self.assertGreaterEqual(jobs_index, 0, "workflow must contain the jobs mapping")
        job_header = f"  {job_name}:"
        job_start_index = next(
            (
                index
                for index, line in enumerate(lines[jobs_index + 1 :], jobs_index + 1)
                if line.rstrip("\r\n") == job_header
            ),
            -1,
        )
        self.assertGreaterEqual(job_start_index, 0, f"workflow omits jobs.{job_name}")

        def is_job_header(line: str) -> bool:
            if not line.startswith("  ") or line.startswith("    "):
                return False
            body = line[2:].rstrip("\r\n")
            if not body.endswith(":") or body.startswith("#"):
                return False
            key = body[:-1]
            return bool(key) and all(char.isalnum() or char in "-_" for char in key)

        job_end_index = next(
            (
                index
                for index in range(job_start_index + 1, len(lines))
                if is_job_header(lines[index])
            ),
            len(lines),
        )
        step_header = f"      - name: {step_name}"
        step_start_index = next(
            (
                index
                for index in range(job_start_index + 1, job_end_index)
                if lines[index].rstrip("\r\n") == step_header
            ),
            -1,
        )
        self.assertGreaterEqual(
            step_start_index,
            0,
            f"workflow omits jobs.{job_name}.steps[{step_name!r}]",
        )
        step_end_index = next(
            (
                index
                for index in range(step_start_index + 1, job_end_index)
                if lines[index].startswith("      - name: ")
            ),
            job_end_index,
        )
        start = offsets[step_start_index]
        end = (
            offsets[step_end_index] if step_end_index < len(offsets) else len(workflow)
        )
        step = workflow[start:end]
        self.assertEqual(
            step.count(old), 1, "mutation target must occur once in the named step"
        )
        changed_step = step.replace(old, new, 1)
        self.assertNotEqual(changed_step, step, "the named step mutation must apply")
        self.assertIn(new, changed_step)
        mutated = workflow[:start] + changed_step + workflow[end:]
        self.assertEqual(mutated[:start], workflow[:start])
        self.assertEqual(mutated[start + len(changed_step) :], workflow[end:])
        return mutated

    def build_bootstrap_mutations(self, workflow: str) -> tuple[str, ...]:
        return (
            self.mutate_job_step(
                workflow,
                "build",
                "Checkout",
                "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1",
                "actions/checkout@v7",
            ),
            self.mutate_job_step(
                workflow,
                "build",
                "Checkout",
                "persist-credentials: false",
                "persist-credentials: true",
            ),
            self.mutate_job_step(
                workflow,
                "build",
                "Checkout",
                "          persist-credentials: false",
                "          persist-credentials: false\n        continue-on-error: true",
            ),
        )

    def test_checked_in_generic_ci_bootstrap_is_valid(self) -> None:
        toolchain.validate_generic_ci_workflow_text(self.manifest, self.workflow)

    def test_generic_ci_provisions_mingw_under_cygwin_matching_dedicated_workflow(self) -> None:
        # Generic CI runs on windows-2025 with Cygwin's GCC 14 MinGW toolchain
        # (MSYS2's rolling GCC 15 fails to compile OCaml 5.2.1's CAMLnoret
        # runtime) and exports opam's internal Cygwin bin directory onto PATH.
        toolchain.validate_generic_ci_workflow_text(self.manifest, self.workflow)
        dedicated = (
            REPO_ROOT / ".github/workflows/build-ocaml.yml"
        ).read_text(encoding="utf-8")
        toolchain.validate_workflow_text(self.manifest, dedicated)

    def test_rejects_ci_yml_dropping_or_gating_its_own_lock_tests(self) -> None:
        """build-ocaml.yml no longer runs on ci.yml edits (OCAML03 "Triggers"),
        so ci.yml's contracts job must keep running this test, unconditionally."""

        command = toolchain.GENERIC_CI_LOCK_TEST_COMMAND
        step = "      - name: Verify repo-wide metadata contracts\n"
        cases = (
            # The line removed.
            self.workflow.replace(f"          {command}\n", "", 1),
            # The line commented out.
            self.workflow.replace(f"          {command}\n", f"          # {command}\n", 1),
            # The step made conditional.
            self.workflow.replace(step, step + "        if: false\n", 1),
            # The job made conditional.
            self.workflow.replace(
                "  contracts:\n    name: Repo-wide metadata contracts\n",
                "  contracts:\n    name: Repo-wide metadata contracts\n    if: false\n",
                1,
            ),
            # The job made conditional after its steps (key order is free): a
            # four-space key after the step's run block is a job key.
            self.workflow.replace(
                f"          {command}\n",
                f"          {command}\n    if: false\n",
                1,
            ),
            # The job's failure tolerated.
            self.workflow.replace(
                "  contracts:\n    name: Repo-wide metadata contracts\n",
                "  contracts:\n    name: Repo-wide metadata contracts\n    continue-on-error: true\n",
                1,
            ),
            # The step's failure tolerated.
            self.workflow.replace(step, step + "        continue-on-error: true\n", 1),
            # A shell without -e, so a failing test no longer fails the step.
            self.workflow.replace(step, step + "        shell: bash {0}\n", 1),
        )
        for index, workflow in enumerate(cases):
            with self.subTest(case=index):
                self.assertNotEqual(workflow, self.workflow, "mutation must apply")
                with self.assertRaises(toolchain.ContractError):
                    toolchain.validate_generic_ci_workflow_text(self.manifest, workflow)

    def test_rejects_ci_yml_dropping_its_windows_probe_regression(self) -> None:
        command = toolchain.GENERIC_CI_WINDOWS_PROBE_TEST_COMMAND
        cases = (
            self.workflow.replace(f"          {command}\n", "", 1),
            self.workflow.replace(
                f"          {command}\n", f"          # {command}\n", 1
            ),
        )
        for index, workflow in enumerate(cases):
            with self.subTest(case=index):
                self.assertNotEqual(workflow, self.workflow, "mutation must apply")
                with self.assertRaises(toolchain.ContractError):
                    toolchain.validate_generic_ci_workflow_text(self.manifest, workflow)

    def test_rejects_mutable_or_weakened_bootstrap_identity(self) -> None:
        cases = (
            *self.build_bootstrap_mutations(self.workflow),
            self.mutate_job_step(
                self.workflow,
                "build",
                "Set up reviewed OCaml compiler and repository",
                "ocaml/setup-ocaml@15d660006c1d3110d77c34b7faa3bddefe8b82f0",
                "ocaml/setup-ocaml@v3",
            ),
            self.mutate_job_step(
                self.workflow,
                "ocaml-capability-gate",
                "Set up reviewed OCaml compiler and repository",
                "GIT_CONFIG_VALUE_0: 'false'",
                "GIT_CONFIG_VALUE_0: 'true'",
            ),
            self.mutate_job_step(
                self.workflow,
                "build",
                "Set up reviewed OCaml compiler and repository",
                "GIT_CONFIG_VALUE_0: 'false'",
                "GIT_CONFIG_VALUE_0: 'true'",
            ),
            self.mutate_job_step(
                self.workflow,
                "build",
                "Set up reviewed OCaml compiler and repository",
                "matrix.sharded != true || contains(matrix.languages, 'ocaml')",
                "matrix.sharded != true",
            ),
            self.mutate_job_step(
                self.workflow,
                "build",
                "Set up reviewed OCaml compiler and repository",
                "ocaml-compiler: ocaml-base-compiler.5.2.1",
                "ocaml-compiler: ${{ env.OCAML_VERSION }}",
            ),
            self.mutate_job_step(
                self.workflow,
                "build",
                "Set up reviewed OCaml compiler and repository",
                "opam-repository.git#ba8cc66eb9e5baae7ebc88cf77f4c488d63d87ff",
                "opam-repository.git#master",
            ),
            self.mutate_job_step(
                self.workflow,
                "build",
                "Set up reviewed OCaml compiler and repository",
                "opam-pin: false",
                "opam-pin: true",
            ),
            self.mutate_job_step(
                self.workflow,
                "build",
                "Set up reviewed OCaml compiler and repository",
                "dune-cache: false",
                "dune-cache: true",
            ),
            self.mutate_job_step(
                self.workflow,
                "build",
                "Set up reviewed OCaml compiler and repository",
                "-${{ github.run_attempt }}-build-",
                "-build-",
            ),
            self.mutate_job_step(
                self.workflow,
                "build",
                "Set up reviewed OCaml compiler and repository",
                "windows-compiler: mingw",
                "windows-compiler: msvc",
            ),
            self.mutate_job_step(
                self.workflow,
                "build",
                "Set up reviewed OCaml compiler and repository",
                "windows-environment: cygwin",
                "windows-environment: msys2",
            ),
            self.mutate_job_step(
                self.workflow,
                "build",
                "Set up reviewed OCaml compiler and repository",
                "github-token: ${{ github.token }}",
                "github-token: token",
            ),
        )
        for index, workflow in enumerate(cases):
            with self.subTest(case=index), self.assertRaises(toolchain.ContractError):
                toolchain.validate_generic_ci_workflow_text(self.manifest, workflow)

    def test_build_bootstrap_mutations_ignore_later_duplicate_literals(self) -> None:
        native_start, native_end = self._named_job_span(
            self.workflow, "go-build-tool-native-resolver"
        )
        native_job = self.workflow[native_start:native_end]
        self.assertLess(
            self._named_job_span(self.workflow, "build")[0],
            self._named_job_span(self.workflow, "go-build-tool-native-resolver")[0],
        )
        self.assertIn(
            "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1",
            native_job,
        )
        self.assertIn("persist-credentials: false", native_job)

        for index, mutated in enumerate(self.build_bootstrap_mutations(self.workflow)):
            with self.subTest(case=index):
                native_start, native_end = self._named_job_span(
                    mutated, "go-build-tool-native-resolver"
                )
                self.assertEqual(
                    native_job,
                    mutated[native_start:native_end],
                    "an unrelated later job must remain byte-identical",
                )
                with self.assertRaises(toolchain.ContractError):
                    toolchain.validate_generic_ci_workflow_text(self.manifest, mutated)

    @staticmethod
    def _named_job_span(workflow: str, job_name: str) -> tuple[int, int]:
        lines = workflow.splitlines(keepends=True)
        offsets: list[int] = []
        offset = 0
        for line in lines:
            offsets.append(offset)
            offset += len(line)
        jobs_index = next(
            index for index, line in enumerate(lines) if line.rstrip("\r\n") == "jobs:"
        )
        start_index = next(
            index
            for index, line in enumerate(lines[jobs_index + 1 :], jobs_index + 1)
            if line.rstrip("\r\n") == f"  {job_name}:"
        )
        for end_index in range(start_index + 1, len(lines)):
            line = lines[end_index]
            if (
                line.startswith("  ")
                and not line.startswith("    ")
                and line[2] != "#"
                and line.rstrip("\r\n").endswith(":")
            ):
                return offsets[start_index], offsets[end_index]
        return offsets[start_index], len(workflow)

    def test_rejects_missing_runtime_repository_or_checksum_evidence(self) -> None:
        cases = (
            self.mutate(
                "              command -v x86_64-w64-mingw32-gcc\n", ""
            ),
            self.mutate_last(
                'test "$(opam --version)" = "2.5.2"',
                'test "$(opam --version)" = "2.4.0"',
            ),
            self.mutate_last(
                'test "$(opam exec -- ocamlc -version | tr -d \'\\r\')" = "5.2.1"',
                "test -n \"$(opam exec -- ocamlc -version | tr -d '\\r')\"",
            ),
            self.mutate_last(
                "validate-repository-report \\",
                "validate-runtime \\",
            ),
            self.mutate_last("--yes --require-checksums", "--yes"),
            self.mutate(
                "printf 'OPAMREQUIRECHECKSUMS=true\\n' >> \"$GITHUB_ENV\"",
                "printf 'OPAMREQUIRECHECKSUMS=false\\n' >> \"$GITHUB_ENV\"",
            ),
            self.mutate(
                "validate-runtime",
                "validate-repository",
                count=1,
            ),
            self.mutate(
                "          printf 'OPAMREQUIRECHECKSUMS=true\\n' >> \"$GITHUB_ENV\"",
                "          printf 'OPAMREQUIRECHECKSUMS=true\\n' >> \"$GITHUB_ENV\"\n"
                "          echo unreviewed",
            ),
        )
        for index, workflow in enumerate(cases):
            with self.subTest(case=index), self.assertRaises(toolchain.ContractError):
                toolchain.validate_generic_ci_workflow_text(self.manifest, workflow)

    def test_rejects_platform_or_serialization_regressions(self) -> None:
        build_guard = (
            "      - name: Build and test affected packages\n"
            "        id: pr_build\n"
            "        if: needs.detect.outputs.full_build != 'true' && "
            "(runner.os != 'Windows' || needs.detect.outputs.needs_swift == 'true' || "
            "needs.detect.outputs.needs_elixir == 'true' || needs.detect.outputs.needs_dotnet == 'true' || "
            "needs.detect.outputs.needs_ocaml == 'true'"
        )
        self.assertEqual(self.workflow.count(build_guard), 1)
        build_without_ocaml = build_guard.removesuffix(
            " || needs.detect.outputs.needs_ocaml == 'true'"
        )
        cases = (
            # The daily cross-OS full build is OCaml's only generic-CI macOS
            # coverage; dropping macOS from it must be rejected.
            self.mutate(
                "for platform in (MACOS, WINDOWS):",
                "for platform in (WINDOWS,):",
            ),
            self.mutate('              or flag("NEEDS_OCAML")\n', ""),
            self.workflow.replace(build_guard, build_without_ocaml, 1),
            # A worker override on either build brings back the whole-shard
            # serialization that timed out main (#17631).
            self.mutate(
                "          $BT -root . -plan-file", "          $BT -jobs 1 -root . -plan-file"
            ),
            self.mutate(
                "          $BT \\\n            -root . \\",
                "          $BT \\\n            -root . \\\n            -jobs=1 \\",
            ),
            self.mutate(
                "          PLAN_FLAG=()\n",
                "          job_flags=(-jobs 1)\n          PLAN_FLAG=()\n",
            ),
            # And both must still invoke the build tool at all.
            self.mutate("          $BT -root . -plan-file", "          ./other -root . -plan-file"),
            self.mutate("          $BT \\\n            -root . \\", "          $BT \\\n            -root=. \\"),
            self.mutate(
                '              or flag("NEEDS_OCAML")',
                '              or False or flag("NEEDS_OCAML")',
            ),
        )
        for index, workflow in enumerate(cases):
            with self.subTest(case=index), self.assertRaises(toolchain.ContractError):
                toolchain.validate_generic_ci_workflow_text(self.manifest, workflow)


class OcamlExecutorLockTests(unittest.TestCase):
    """The executor lock is what lets CI run OCaml beside other languages."""

    def setUp(self) -> None:
        self.source = (REPO_ROOT / toolchain.EXECUTOR_RELATIVE_PATH).read_text(
            encoding="utf-8"
        )

    def test_checked_in_executor_takes_the_opam_switch_lock(self) -> None:
        toolchain.validate_executor_opam_lock_text(self.source)
        toolchain.validate_executor_opam_lock(REPO_ROOT)

    def test_rejects_an_executor_without_the_lock(self) -> None:
        cases = (
            self.source.replace(toolchain.OPAM_LOCK_DECLARATION, "const Other = 1"),
            self.source.replace("keys[OpamSwitchLockKey] = true", "_ = OpamSwitchLockKey"),
            self.source.replace(
                'if pkg.Language == "ocaml" || opamCommandRe.MatchString(command) {',
                "if opamCommandRe.MatchString(command) {",
            ),
        )
        for index, source in enumerate(cases):
            self.assertNotEqual(source, self.source, index)
            with self.subTest(case=index), self.assertRaises(toolchain.ContractError):
                toolchain.validate_executor_opam_lock_text(source)

    def test_rejects_a_missing_executor_file(self) -> None:
        with tempfile.TemporaryDirectory() as tmp, self.assertRaises(toolchain.ContractError):
            toolchain.validate_executor_opam_lock(Path(tmp))


class RestrictedWorkflowParserTests(unittest.TestCase):
    def test_parses_supported_scalar_sequence_mapping_and_blocks(self) -> None:
        document = toolchain.parse_restricted_workflow_yaml(
            "name: 'closed'\n"
            "items:\n"
            "  - scalar\n"
            "  - key: value\n"
            "    nested:\n"
            "      child: yes\n"
            "  - empty:\n"
            "  - child:\n"
            "      value: nested\n"
            "  - run: |\n"
            "      first\n"
            "\n"
            "      second\n"
            "empty_block: |\n"
            "\n"
        )

        self.assertEqual("closed", document["name"])
        self.assertEqual("scalar", document["items"][0])
        self.assertEqual(
            {"key": "value", "nested": {"child": "yes"}},
            document["items"][1],
        )
        self.assertEqual({"empty": None}, document["items"][2])
        self.assertEqual(
            {"child": {"value": "nested"}},
            document["items"][3],
        )
        self.assertEqual({"run": "first\n\nsecond"}, document["items"][4])
        self.assertEqual("", document["empty_block"])

    def test_parses_empty_sequence_item_with_nested_value(self) -> None:
        document = toolchain.parse_restricted_workflow_yaml(
            "root:\n  - \n    key: value\n"
        )
        self.assertEqual({"root": [{"key": "value"}]}, document)

    def test_rejects_invalid_yaml_subset_shapes(self) -> None:
        cases = (
            ("", "empty"),
            ("key:\tvalue\n", "tab"),
            (" key: value\n", "indentation"),
            ("  key: value\n", "indentation zero"),
            ("not-a-mapping\n", "supported mapping"),
            ("root:\n  - \n", "empty sequence item"),
            ("root:\n  - scalar\n    key: value\n", "sequence indentation"),
            ("root:\n  key: value\n    child: value\n", "mapping indentation"),
            ("root:\n  - key: value\n      - child\n", "non-mapping continuation"),
            ("root:\n  - key: value\n    key: other\n", "duplicates keys"),
            ("key: one\nkey: two\n", "duplicates"),
            ("run: >\n  echo folded\n", "folded block scalar"),
            ("- scalar\n", "root must be"),
        )
        for text, message in cases:
            with (
                self.subTest(text=text),
                self.assertRaisesRegex(toolchain.ContractError, message),
            ):
                toolchain.parse_restricted_workflow_yaml(text)


class OcamlToolchainShapeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.manifest = toolchain.load_manifest(REPO_ROOT)

    def assert_rejected(self, mutator: object, message: str) -> None:
        document = copy.deepcopy(self.manifest)
        mutator(document)  # type: ignore[operator]
        with self.assertRaisesRegex(toolchain.ContractError, message):
            toolchain.validate_manifest_shape(document)

    def test_rejects_unknown_top_level_key(self) -> None:
        self.assert_rejected(
            lambda document: document.__setitem__("extra", True),
            "unknown keys",
        )

    def test_rejects_missing_direct_version(self) -> None:
        self.assert_rejected(
            lambda document: document["direct_versions"].pop("ocamlformat"),
            "direct_versions",
        )

    def test_rejects_malformed_action_commit(self) -> None:
        self.assert_rejected(
            lambda document: document["actions"].__setitem__("setup_ocaml", "v3"),
            "40 lowercase hexadecimal",
        )

    def test_rejects_unknown_target(self) -> None:
        self.assert_rejected(
            lambda document: document["targets"].__setitem__(
                "freebsd-x64",
                copy.deepcopy(document["targets"]["linux-x64"]),
            ),
            "targets",
        )

    def test_rejects_target_path_traversal(self) -> None:
        self.assert_rejected(
            lambda document: document["targets"]["linux-x64"].__setitem__(
                "lock_file", "../outside.opam.locked"
            ),
            "safe relative path",
        )

    def test_rejects_non_normalized_target_path(self) -> None:
        self.assert_rejected(
            lambda document: document["targets"]["linux-x64"].__setitem__(
                "lock_file", "linux-x64//coding-adventures-my-pkg.opam.locked"
            ),
            "safe relative path",
        )

    def test_rejects_windows_compiler_on_unix(self) -> None:
        self.assert_rejected(
            lambda document: document["targets"]["linux-x64"].__setitem__(
                "windows_compiler", "mingw"
            ),
            "windows_compiler",
        )

    def test_rejects_missing_windows_compiler(self) -> None:
        self.assert_rejected(
            lambda document: document["targets"]["windows-x64"].__setitem__(
                "windows_compiler", None
            ),
            "windows_compiler",
        )

    def test_rejects_other_closed_shape_drift(self) -> None:
        cases = (
            (
                lambda document: document.__setitem__("schema_version", 2),
                "schema_version",
            ),
            (
                lambda document: document["direct_versions"].__setitem__(
                    "ocaml", "five"
                ),
                "semantic version",
            ),
            (
                lambda document: document["direct_versions"].__setitem__(
                    "ocaml", "5.2.2"
                ),
                "reviewed version",
            ),
            (
                lambda document: document["actions"].__setitem__("checkout", "0" * 40),
                "reviewed commit",
            ),
            (
                lambda document: document.__setitem__(
                    "opam_repository_commit", "0" * 40
                ),
                "reviewed commit",
            ),
            (
                lambda document: document.__setitem__(
                    "fixture_input_sha256", "not-a-digest"
                ),
                "SHA-256",
            ),
            (
                lambda document: document["targets"]["linux-x64"].__setitem__(
                    "runner_arch", "ARM64"
                ),
                "runner_arch",
            ),
            (
                lambda document: document["targets"]["linux-x64"].__setitem__(
                    "lock_file",
                    "windows-x64/coding-adventures-my-pkg.opam.locked",
                ),
                "target directory",
            ),
            (
                lambda document: document["targets"]["linux-x64"].__setitem__(
                    "receipt_file", "linux-x64/packages.txt"
                ),
                "target directory",
            ),
            (
                lambda document: document["targets"]["linux-x64"][
                    "runner_image"
                ].__setitem__("image_os", ""),
                "must be nonempty",
            ),
        )
        for mutate, message in cases:
            with self.subTest(message=message):
                self.assert_rejected(mutate, message)

    def test_rejects_non_object_manifest(self) -> None:
        with self.assertRaisesRegex(toolchain.ContractError, "must be an object"):
            toolchain.validate_manifest_shape([])


class OcamlToolchainWorkflowTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.manifest = toolchain.load_manifest(REPO_ROOT)
        cls.workflow = (REPO_ROOT / ".github/workflows/build-ocaml.yml").read_text(
            encoding="utf-8"
        )

    def test_rejects_missing_contract_fragments(self) -> None:
        cases = (
            ("diff -u", "required fragment"),
            ("ubuntu-24.04", "contract job"),
            ("1.9.0", "environment"),
        )
        for removed, message in cases:
            with (
                self.subTest(removed=removed),
                self.assertRaisesRegex(toolchain.ContractError, message),
            ):
                toolchain.validate_workflow_text(
                    self.manifest, self.workflow.replace(removed, "REMOVED")
                )

    def test_rejects_missing_or_altered_archive_mirror(self) -> None:
        mirror = 'archive-mirrors: "https://opam.ocaml.org/cache"'
        self.assertIn(mirror, self.workflow)
        cases = (
            self.workflow.replace(mirror, 'archive-mirrors: "https://example.invalid"'),
            self.workflow.replace(
                'printf \'archive-mirrors: "https://opam.ocaml.org/cache"\\n\' >> "$opam_config"',
                'printf \'archive-mirrors: "https://opam.ocaml.org/cache"\\n\' >> "$opam_config"\n'
                "          curl evil.example",
            ),
            self.workflow.replace("Add the opam archive mirror", "Renamed"),
            self.workflow.replace(
                "printf 'archive-mirrors:", "opam install --no-checksums; printf 'archive-mirrors:"
            ),
        )
        for index, workflow in enumerate(cases):
            with (
                self.subTest(case=index),
                self.assertRaises(toolchain.ContractError),
            ):
                toolchain.validate_workflow_text(self.manifest, workflow)

    def test_rejects_checksum_bypasses_anywhere(self) -> None:
        for bypass in (
            "--no-checksums",
            "--skip-updates",
            "OPAMNOCHECKSUMS=1",
            "OPAMREQUIRECHECKSUMS=false",
            "OPAMREQUIRECHECKSUMS=0",
            "--assume-depexts",
            "--no-depexts",
        ):
            with (
                self.subTest(bypass=bypass),
                self.assertRaises(toolchain.ContractError),
            ):
                toolchain.validate_workflow_text(
                    self.manifest, self.workflow + "\n# " + bypass + "\n"
                )

    def test_rejects_forbidden_workflow_constructs(self) -> None:
        for forbidden in (
            "continue-on-error: true",
            "run: command || true",
            "${{ secrets.TOKEN }}",
            "dune-cache: true",
            "opam-pin: true",
        ):
            with (
                self.subTest(forbidden=forbidden),
                self.assertRaisesRegex(toolchain.ContractError, "forbidden"),
            ):
                toolchain.validate_workflow_text(
                    self.manifest, f"{self.workflow}\n# {forbidden}\n"
                )

    def test_rejects_unpinned_action_references(self) -> None:
        for reference in ("actions/example", "actions/example@v1"):
            with (
                self.subTest(reference=reference),
                self.assertRaises(toolchain.ContractError),
            ):
                toolchain.validate_workflow_text(
                    self.manifest,
                    f"{self.workflow}\nextra:\n  uses: {reference}\n",
                )

    def test_rejects_permission_fragment_hidden_in_block_scalar(self) -> None:
        workflow = self.workflow.replace(
            "permissions:\n  contents: read", "permissions: write-all", 1
        ).replace(
            "name: OCaml toolchain",
            "name: |\n  permissions:\n    contents: read",
            1,
        )

        with self.assertRaisesRegex(toolchain.ContractError, "workflow name"):
            toolchain.validate_workflow_text(self.manifest, workflow)

    def test_rejects_folded_run_block_that_skips_lock_diff(self) -> None:
        workflow = self.workflow.replace(
            "      - name: Compare fresh solve with reviewed evidence\n"
            "        shell: bash\n"
            "        env:\n"
            "          TARGET: ${{ matrix.target }}\n"
            "        run: |",
            "      - name: Compare fresh solve with reviewed evidence\n"
            "        shell: bash\n"
            "        env:\n"
            "          TARGET: ${{ matrix.target }}\n"
            "        run: >",
            1,
        )
        self.assertNotEqual(self.workflow, workflow)

        with self.assertRaisesRegex(toolchain.ContractError, "folded block scalar"):
            toolchain.validate_workflow_text(self.manifest, workflow)

    def test_rejects_extra_commit_pinned_action(self) -> None:
        workflow = (
            f"{self.workflow}\nextra:\n"
            "  uses: attacker/example@0000000000000000000000000000000000000000\n"
        )

        with self.assertRaisesRegex(toolchain.ContractError, "action allowlist"):
            toolchain.validate_workflow_text(self.manifest, workflow)

    def _matrix_rows(self) -> list[dict[str, str]]:
        return [
            {
                "target": name,
                "runner": target["runner"],
                "runner-os": target["runner_os"],
                "runner-arch": target["runner_arch"],
            }
            for name, target in self.manifest["targets"].items()
        ]

    def test_macos_runs_only_on_the_daily_schedule_and_dispatch(self) -> None:
        # The expression keeps every target for scheduled/dispatched runs and
        # drops only macOS for pull requests and pushes.
        expression = toolchain.scheduled_matrix_include_expression(self._matrix_rows())
        # The two single-quoted literals are the daily list, then the
        # per-change list.
        daily, per_change = (
            json.loads(literal) for literal in re.findall(r"'(\[[^']*\])'", expression)
        )
        self.assertEqual(
            ["linux-x64", "macos-arm64", "windows-x64"],
            [row["target"] for row in daily],
        )
        self.assertEqual(
            ["linux-x64", "windows-x64"], [row["target"] for row in per_change]
        )
        self.assertIn("github.event_name == 'schedule'", expression)
        self.assertIn("github.event_name == 'workflow_dispatch'", expression)
        # Both matrices carry it, and nothing else lists a target statically.
        self.assertEqual(2, self.workflow.count(f"include: {expression}\n"))
        self.assertNotIn("- target: macos-arm64", self.workflow)

    def test_rejects_quote_inside_a_matrix_value(self) -> None:
        rows = self._matrix_rows()
        rows[0]["runner"] = "ubuntu-24.04' || 'x"
        with self.assertRaisesRegex(toolchain.ContractError, "single quotes"):
            toolchain.scheduled_matrix_include_expression(rows)

    def test_rejects_matrix_drift_in_only_one_job(self) -> None:
        expression = toolchain.scheduled_matrix_include_expression(self._matrix_rows())
        daily_macos = (
            '{"target":"macos-arm64","runner":"macos-15",'
            '"runner-os":"macOS","runner-arch":"ARM64"},'
        )
        self.assertEqual(1, expression.count(daily_macos))
        cases = (
            # macOS dropped from the daily run of the fresh-solve job only.
            expression.replace(daily_macos, "", 1),
            # macOS back on every pull request.
            expression.replace(
                "|| '[",
                "|| '[" + daily_macos,
                1,
            ),
            # The schedule test inverted, so macOS runs on changes instead.
            expression.replace("== 'schedule'", "!= 'schedule'", 1),
        )
        for index, mutated in enumerate(cases):
            with self.subTest(case=index):
                self.assertNotEqual(expression, mutated)
                workflow = self.workflow.replace(expression, mutated, 1)
                with self.assertRaisesRegex(toolchain.ContractError, "target matrix"):
                    toolchain.validate_workflow_text(self.manifest, workflow)

    def test_rejects_a_static_three_target_matrix(self) -> None:
        # The old form ran macOS on every change; it must not come back.
        expression = toolchain.scheduled_matrix_include_expression(self._matrix_rows())
        static = "\n" + "".join(
            f"          - target: {row['target']}\n"
            f"            runner: {row['runner']}\n"
            f"            runner-os: {row['runner-os']}\n"
            f"            runner-arch: {row['runner-arch']}\n"
            for row in self._matrix_rows()
        ).rstrip("\n")
        workflow = self.workflow.replace(f"include: {expression}", "include:" + static, 1)
        self.assertNotEqual(self.workflow, workflow)
        with self.assertRaisesRegex(toolchain.ContractError, "target matrix"):
            toolchain.validate_workflow_text(self.manifest, workflow)

    def test_rejects_missing_or_changed_daily_schedule(self) -> None:
        schedule = "  schedule:\n    - cron: '37 7 * * *'\n"
        self.assertEqual(1, self.workflow.count(schedule))
        cases = (
            (self.workflow.replace(schedule, "", 1), "on keys"),
            (
                self.workflow.replace("'37 7 * * *'", "'37 7 * * 0'", 1),
                "on.schedule",
            ),
            (
                self.workflow.replace(
                    schedule, schedule + "    - cron: '0 * * * *'\n", 1
                ),
                "on.schedule",
            ),
        )
        for index, (workflow, message) in enumerate(cases):
            with self.subTest(case=index), self.assertRaisesRegex(
                toolchain.ContractError, message
            ):
                toolchain.validate_workflow_text(self.manifest, workflow)

    def test_rejects_required_commands_hidden_in_comments(self) -> None:
        cases = (
            self.workflow.replace(
                "          opam install . --deps-only --with-test --with-dev-setup \\",
                "          # opam install . --deps-only --with-test --with-dev-setup \\",
                1,
            ),
            self.workflow.replace(
                '                  cmd.exe /D /S /C "$command"',
                '                  # cmd.exe /D /S /C "$command"',
                1,
            ),
            self.workflow.replace(
                '                  sh -c "$command"',
                '                  # sh -c "$command"',
                1,
            ),
        )
        for index, workflow in enumerate(cases):
            with (
                self.subTest(case=index),
                self.assertRaisesRegex(toolchain.ContractError, "reviewed digest"),
            ):
                toolchain.validate_workflow_text(self.manifest, workflow)

    def test_rejects_noop_shell_and_redirected_artifacts(self) -> None:
        cases = (
            self.workflow.replace(
                "        shell: bash",
                '        shell: bash -c "exit 0" {0}',
                1,
            ),
            self.workflow.replace(
                "path: ${{ runner.temp }}/ocaml03-evidence/${{ matrix.target }}",
                "path: .github/workflows/build-ocaml.yml",
                1,
            ),
            self.workflow.replace(
                "path: ${{ runner.temp }}/ocaml03-coverage/${{ matrix.target }}",
                "path: .github/workflows/build-ocaml.yml",
                1,
            ),
        )
        for index, workflow in enumerate(cases):
            with self.subTest(case=index), self.assertRaises(toolchain.ContractError):
                toolchain.validate_workflow_text(self.manifest, workflow)

    def test_rejects_structural_job_action_and_step_drift(self) -> None:
        cases = (
            self.workflow.replace("fail-fast: false", "fail-fast: true", 1),
            self.workflow.replace("actions/checkout@", "attacker/checkout@", 1),
            self.workflow.replace("persist-credentials: false", "other: false", 1),
            self.workflow.replace("ocaml/setup-ocaml@", "attacker/setup-ocaml@", 1),
            self.workflow.replace(
                "GIT_CONFIG_VALUE_0: 'false'", "GIT_CONFIG_VALUE_0: 'true'", 1
            ),
            self.workflow.replace(
                "github-token: ${{ github.token }}", "github-token: token", 1
            ),
            self.workflow.replace(
                "ocaml-compiler: ocaml-base-compiler.5.2.1",
                "ocaml-compiler: ${{ env.OCAML_VERSION }}",
                1,
            ),
            self.workflow.replace(
                "actions/upload-artifact@", "attacker/upload-artifact@", 1
            ),
            self.workflow.replace("if-no-files-found: error", "unexpected: error", 1),
            self.workflow.replace("retention-days: 7", "retention-days: 8", 1),
            self.workflow.replace("needs: contract", "needs: other", 1),
            self.workflow.replace(
                "      - name: Generate fresh solver evidence",
                "      - name: Require the reviewed runner and opam bootstrap",
                1,
            ),
            self.workflow.replace(
                "      - name: Generate fresh solver evidence",
                "      - name: Renamed fresh solver evidence",
                1,
            ),
            self.workflow.replace(
                "      - name: Run both scaffold kinds line by line",
                "      - name: Renamed locked scaffold execution",
                1,
            ),
            self.workflow.replace(
                "      - name: Validate closed manifest, evidence, and workflow",
                "      - name: Validate closed manifest, evidence, and workflow\n"
                "        timeout-minutes: 1",
                1,
            ),
            # Widening the push trigger back to every branch is refused.
            self.workflow.replace("branches: [main]", "branches: ['**']", 1),
            # And so is watching ci.yml again.
            self.workflow.replace(
                "      - '.github/workflows/build-ocaml.yml'\n",
                "      - '.github/workflows/build-ocaml.yml'\n"
                "      - '.github/workflows/ci.yml'\n",
                1,
            ),
            self.workflow.replace(
                "workflow_dispatch:", "workflow_dispatch:\n    x: y", 1
            ),
        )
        for index, workflow in enumerate(cases):
            with self.subTest(case=index), self.assertRaises(toolchain.ContractError):
                toolchain.validate_workflow_text(self.manifest, workflow)

    def test_rejects_automatic_token_outside_reviewed_setup_inputs(self) -> None:
        workflow = (
            f"{self.workflow}\n"
            "# An extra token reference must fail even when hidden in a comment:\n"
            "# ${{ github.token }}\n"
        )

        with self.assertRaisesRegex(toolchain.ContractError, "token use"):
            toolchain.validate_workflow_text(self.manifest, workflow)

    def test_workflow_type_helpers_reject_wrong_shapes(self) -> None:
        for function, value in (
            (toolchain._workflow_mapping, []),
            (toolchain._workflow_sequence, {}),
            (toolchain._workflow_string, None),
        ):
            with (
                self.subTest(function=function.__name__),
                self.assertRaises(toolchain.ContractError),
            ):
                function(value, "test")


class OcamlToolchainDigestTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp_dir = tempfile.TemporaryDirectory()
        self.root = Path(self.temp_dir.name)
        (self.root / "code/packages/ocaml").mkdir(parents=True)
        self.fixture_root = self.root / "code/specs/fixtures/ocaml-toolchain"
        self.fixture_root.mkdir(parents=True)

        source_fixture_root = REPO_ROOT / "code/specs/fixtures/scaffold-generator"
        for kind in ("ocaml-library", "ocaml-program"):
            destination = self.root / "code/specs/fixtures/scaffold-generator" / kind
            destination.mkdir(parents=True)
            for filename in (
                "coding-adventures-my-pkg.opam",
                "BUILD",
                "BUILD_windows",
            ):
                source = source_fixture_root / kind / filename
                (destination / filename).write_bytes(source.read_bytes())

        self.manifest = copy.deepcopy(toolchain.load_manifest(REPO_ROOT))
        for target in self.manifest["targets"].values():
            for path_key, digest_key in (
                ("lock_file", "lock_sha256"),
                ("receipt_file", "receipt_sha256"),
            ):
                path = self.fixture_root / target[path_key]
                path.parent.mkdir(parents=True, exist_ok=True)
                if path_key == "lock_file":
                    content = "\n".join(
                        f'"{name}" {{= "{version}"}}'
                        for name, version in self.manifest["direct_versions"].items()
                    ).encode("utf-8")
                else:
                    content = b"ocaml.5.2.1\n"
                path.write_bytes(content)
                target[digest_key] = hashlib.sha256(content).hexdigest()

        input_path = (
            self.root
            / "code/specs/fixtures/scaffold-generator/ocaml-library"
            / "coding-adventures-my-pkg.opam"
        )
        self.manifest["fixture_input_sha256"] = hashlib.sha256(
            input_path.read_bytes()
        ).hexdigest()
        (self.fixture_root / "toolchain-lock.json").write_text(
            json.dumps(self.manifest), encoding="utf-8"
        )

    def tearDown(self) -> None:
        self.temp_dir.cleanup()

    def test_accepts_matching_regular_evidence(self) -> None:
        toolchain.validate_repository(self.root, check_workflow=False)

    def test_rejects_evidence_digest_mismatch(self) -> None:
        target = self.manifest["targets"]["linux-x64"]
        (self.fixture_root / target["receipt_file"]).write_text(
            "tampered\n", encoding="utf-8"
        )

        with self.assertRaisesRegex(toolchain.ContractError, "digest mismatch"):
            toolchain.validate_repository(self.root, check_workflow=False)

    def test_rejects_missing_evidence(self) -> None:
        target = self.manifest["targets"]["linux-x64"]
        (self.fixture_root / target["receipt_file"]).unlink()

        with self.assertRaisesRegex(toolchain.ContractError, "regular file"):
            toolchain.validate_repository(self.root, check_workflow=False)

    def test_rejects_different_fixture_inputs(self) -> None:
        program = (
            self.root
            / "code/specs/fixtures/scaffold-generator/ocaml-program"
            / "coding-adventures-my-pkg.opam"
        )
        program.write_text("different\n", encoding="utf-8")

        with self.assertRaisesRegex(toolchain.ContractError, "inputs differ"):
            toolchain.validate_repository(self.root, check_workflow=False)

    def test_rejects_lock_without_direct_dependency(self) -> None:
        target = self.manifest["targets"]["linux-x64"]
        lock = self.fixture_root / target["lock_file"]
        content = lock.read_text(encoding="utf-8").replace('"dune" {= "3.17.2"}', "")
        lock.write_bytes(content.encode("utf-8"))
        target["lock_sha256"] = hashlib.sha256(content.encode("utf-8")).hexdigest()
        (self.fixture_root / "toolchain-lock.json").write_text(
            json.dumps(self.manifest), encoding="utf-8"
        )

        with self.assertRaisesRegex(toolchain.ContractError, "omits exact"):
            toolchain.validate_repository(self.root, check_workflow=False)

    def test_rejects_symlinked_evidence(self) -> None:
        if sys.platform == "win32":
            self.skipTest("unprivileged Windows cannot reliably create symlinks")
        target = self.manifest["targets"]["linux-x64"]
        path = self.fixture_root / target["receipt_file"]
        path.unlink()
        path.symlink_to(self.fixture_root / target["lock_file"])

        with self.assertRaisesRegex(toolchain.ContractError, "linked path component"):
            toolchain.validate_repository(self.root, check_workflow=False)

    def test_rejects_symlinked_evidence_parent(self) -> None:
        if sys.platform == "win32":
            self.skipTest("unprivileged Windows cannot reliably create symlinks")
        target_dir = self.fixture_root / "linux-x64"
        outside = self.root / "outside-linux-x64"
        target_dir.rename(outside)
        target_dir.symlink_to(outside, target_is_directory=True)

        with self.assertRaisesRegex(toolchain.ContractError, "linked path component"):
            toolchain.validate_repository(self.root, check_workflow=False)

    def test_rejects_scaffold_build_contract_drift(self) -> None:
        build = self.root / "code/specs/fixtures/scaffold-generator/ocaml-library/BUILD"
        build.write_text(
            build.read_text(encoding="utf-8").replace("dune build @fmt", "true"),
            encoding="utf-8",
        )

        with self.assertRaisesRegex(
            toolchain.ContractError, "format, test, and coverage"
        ):
            toolchain.validate_repository(self.root, check_workflow=False)


class OcamlToolchainRuntimeTests(unittest.TestCase):
    def test_repository_report_requires_one_exact_source_field(self) -> None:
        manifest = toolchain.load_manifest(REPO_ROOT)
        source = (
            "git+https://github.com/ocaml/opam-repository.git"
            f"#{manifest['opam_repository_commit']}"
        )
        toolchain.validate_repository_report(
            manifest,
            "default",
            f"# Repository URL Switches\ndefault {source} current\n",
        )

        invalid_reports = (
            f"default {source}-evil current\n",
            f"default {source} {source}\n",
            f"default {source}\ndefault {source}\n",
        )
        for listing in invalid_reports:
            with (
                self.subTest(listing=listing),
                self.assertRaisesRegex(toolchain.ContractError, "reviewed"),
            ):
                toolchain.validate_repository_report(manifest, "default", listing)

        with self.assertRaisesRegex(toolchain.ContractError, "exactly"):
            toolchain.validate_repository_report(
                manifest, "default\nextra", f"default {source}\n"
            )

    def test_exact_tool_versions_accept_expected_outputs(self) -> None:
        manifest = toolchain.load_manifest(REPO_ROOT)
        toolchain.validate_tool_version_outputs(
            manifest,
            {
                "opam": "2.5.2\n",
                "ocaml": "5.2.1\n",
                "dune": "3.17.2\n",
                "alcotest": "1.9.0\n",
                "bisect_ppx": "2.8.3\n",
                "ocamlformat": "0.27.0\n",
            },
        )

    def test_exact_tool_versions_reject_drift(self) -> None:
        manifest = toolchain.load_manifest(REPO_ROOT)
        with self.assertRaisesRegex(toolchain.ContractError, "dune"):
            toolchain.validate_tool_version_outputs(
                manifest,
                {
                    "opam": "2.5.2",
                    "ocaml": "5.2.1",
                    "dune": "3.18.0",
                    "alcotest": "1.9.0",
                    "bisect_ppx": "2.8.3",
                    "ocamlformat": "0.27.0",
                },
            )

    def test_exact_tool_versions_reject_prefix_or_suffix(self) -> None:
        manifest = toolchain.load_manifest(REPO_ROOT)
        base = {
            "opam": "2.5.2",
            "ocaml": "5.2.1",
            "dune": "3.17.2",
            "alcotest": "1.9.0",
            "bisect_ppx": "2.8.3",
            "ocamlformat": "0.27.0",
        }
        for value in ("2.5.2+modified", "prefix-2.5.2"):
            with (
                self.subTest(value=value),
                self.assertRaisesRegex(toolchain.ContractError, "opam"),
            ):
                outputs = dict(base)
                outputs["opam"] = value
                toolchain.validate_tool_version_outputs(manifest, outputs)

    def test_exact_tool_versions_reject_missing_probe(self) -> None:
        manifest = toolchain.load_manifest(REPO_ROOT)
        with self.assertRaisesRegex(toolchain.ContractError, "output keys"):
            toolchain.validate_tool_version_outputs(manifest, {})

    @mock.patch("ocaml_toolchain_lock.subprocess.run")
    def test_runtime_probe_executes_closed_commands(self, run: mock.Mock) -> None:
        outputs = (
            "2.5.2",
            "5.2.1",
            "3.17.2",
            "1.9.0",
            "2.8.3",
            "0.27.0",
        )
        run.side_effect = [
            mock.Mock(returncode=0, stdout=output, stderr="") for output in outputs
        ]

        toolchain.validate_runtime(toolchain.load_manifest(REPO_ROOT))

        self.assertEqual(6, run.call_count)
        self.assertEqual(
            [list(command) for command in toolchain.RUNTIME_COMMANDS.values()],
            [call.args[0] for call in run.call_args_list],
        )
        for name in ("alcotest", "bisect_ppx", "ocamlformat"):
            self.assertIn("--color=never", toolchain.RUNTIME_COMMANDS[name])
        for call in run.call_args_list:
            self.assertTrue(call.kwargs["check"])
            self.assertFalse(call.kwargs["shell"])


class OcamlToolchainLoadingAndCliTests(unittest.TestCase):
    def test_load_manifest_rejects_missing_and_invalid_json(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            with self.assertRaisesRegex(toolchain.ContractError, "missing manifest"):
                toolchain.load_manifest(root)

            path = root / toolchain.MANIFEST_RELATIVE_PATH
            path.parent.mkdir(parents=True)
            path.write_text("{", encoding="utf-8")
            with self.assertRaisesRegex(toolchain.ContractError, "cannot read"):
                toolchain.load_manifest(root)

    def test_cli_validate_repository_passes(self) -> None:
        output = io.StringIO()
        with redirect_stdout(output):
            result = toolchain.main(
                ["validate-repository", "--repo-root", str(REPO_ROOT)]
            )

        self.assertEqual(0, result)
        self.assertIn("passed", output.getvalue())

    @mock.patch("ocaml_toolchain_lock.validate_runtime")
    def test_cli_validate_runtime_passes(self, validate_runtime: mock.Mock) -> None:
        output = io.StringIO()
        with redirect_stdout(output):
            result = toolchain.main(["validate-runtime", "--repo-root", str(REPO_ROOT)])

        self.assertEqual(0, result)
        validate_runtime.assert_called_once()

    @mock.patch(
        "ocaml_toolchain_lock.validate_repository",
        side_effect=toolchain.ContractError("broken"),
    )
    def test_cli_reports_contract_failure(self, _validate: mock.Mock) -> None:
        error = io.StringIO()
        with redirect_stderr(error):
            result = toolchain.main(
                ["validate-repository", "--repo-root", str(REPO_ROOT)]
            )

        self.assertEqual(1, result)
        self.assertIn("broken", error.getvalue())


if __name__ == "__main__":
    unittest.main()
