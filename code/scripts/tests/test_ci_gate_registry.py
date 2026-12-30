"""The CI gate registry and ci.yml must agree.

A gate whose id does not match a real job silently never gates anything; a job
whose `if:` names a flag no gate produces evaluates to the empty string, is never
equal to 'true', and silently never runs. Both failures are invisible in a green
run — the job just reports "skipped" forever — so they are checked here rather
than left to review.

See code/specs/ci-gate-registry.md.
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[3]
REGISTRY = REPO_ROOT / "code" / "specs" / "data" / "ci-gates.json"
WORKFLOW = REPO_ROOT / ".github" / "workflows" / "ci.yml"

# Job keys sit at exactly two spaces of indentation under `jobs:`.
JOB_KEY = re.compile(r"^  ([a-z0-9][a-z0-9-]*):$", re.MULTILINE)
# Every flag reference. Jobs downstream of detect read `needs.detect.outputs`;
# steps inside the detect job itself read `steps.detect.outputs`.
FLAG_REFERENCE = re.compile(r"(?:needs|steps)\.detect\.outputs\.(run_[a-z0-9_]+)")
# Every flag the detect job declares as an output.
FLAG_DECLARATION = re.compile(r"^      (run_[a-z0-9_]+):", re.MULTILINE)


def output_name(gate_id: str) -> str:
    """Mirror of cigates.OutputName in the Go build tool."""
    return "run_" + gate_id.replace("-", "_")


class CIGateRegistryTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.registry = json.loads(REGISTRY.read_text(encoding="utf-8"))
        cls.gates = cls.registry["gates"]
        cls.workflow = WORKFLOW.read_text(encoding="utf-8")
        # Scan for job keys only after `jobs:`; the `on:` block above it also
        # has two-space keys ("push:", "pull_request:") that are not jobs.
        cls.jobs_section = cls.workflow[cls.workflow.index("\njobs:\n") :]
        cls.job_keys = set(JOB_KEY.findall(cls.jobs_section))

    def test_derived_sets_are_not_empty(self) -> None:
        # Every assertion below is driven by a regex over ci.yml. If one of those
        # regexes stops matching — an indentation change, a formatting change —
        # the checks would pass by finding nothing. Fail loudly instead.
        self.assertGreater(len(self.job_keys), 5, "job-key scan found almost nothing")
        self.assertTrue(FLAG_DECLARATION.findall(self.workflow), "no run_* outputs found")
        self.assertTrue(FLAG_REFERENCE.findall(self.workflow), "no run_* references found")
        self.assertNotIn("push", self.job_keys, "job-key scan leaked into the `on:` block")

    # -- registry shape ----------------------------------------------------

    def test_kiln_reusable_workflow_is_an_exact_kiln_owned_input(self) -> None:
        path = ".github/workflows/kiln-sandbox.yml"
        owners = [gate_id for gate_id, gate in self.gates.items() if path in gate.get("paths", [])]
        self.assertEqual(owners, ["kiln-sandbox"])
        self.assertNotIn("**", self.gates["kiln-sandbox"]["paths"])

    def test_schema_version_is_current(self) -> None:
        self.assertEqual(self.registry["schema_version"], 1)

    def test_every_gate_declares_a_description(self) -> None:
        for gate_id, gate in self.gates.items():
            with self.subTest(gate=gate_id):
                self.assertTrue(gate.get("description", "").strip())

    def test_every_gate_can_fire(self) -> None:
        # A gate with neither clause is dead code that reports "skipped" forever.
        for gate_id, gate in self.gates.items():
            with self.subTest(gate=gate_id):
                self.assertTrue(
                    gate.get("packages") or gate.get("paths"),
                    f"gate {gate_id} declares neither packages nor paths",
                )

    def test_every_gate_id_is_a_valid_actions_output_name(self) -> None:
        for gate_id in self.gates:
            with self.subTest(gate=gate_id):
                self.assertRegex(gate_id, r"^[a-z0-9][a-z0-9_-]*$")

    def test_gate_scopes_are_known(self) -> None:
        for gate_id, gate in self.gates.items():
            with self.subTest(gate=gate_id):
                self.assertIn(gate.get("scope", "job"), {"job", "step"})

    def test_declared_packages_exist_on_disk(self) -> None:
        # A typo in a package name makes that clause permanently dead.
        for gate_id, gate in self.gates.items():
            for name in gate.get("packages", []):
                with self.subTest(gate=gate_id, package=name):
                    if "/programs/" in name:
                        language, _, directory = name.partition("/programs/")
                        path = REPO_ROOT / "code" / "programs" / language / directory
                    else:
                        language, _, directory = name.partition("/")
                        path = REPO_ROOT / "code" / "packages" / language / directory
                    self.assertTrue(path.is_dir(), f"{name} does not resolve to {path}")

    def test_declared_paths_have_a_matching_prefix_on_disk(self) -> None:
        # Globs cannot be checked exactly, but the fixed prefix before the first
        # wildcard must exist, which catches renames and typos.
        for gate_id, gate in self.gates.items():
            for pattern in gate.get("paths", []):
                with self.subTest(gate=gate_id, path=pattern):
                    fixed = pattern.split("*")[0].rstrip("/")
                    if not fixed:
                        continue
                    candidate = REPO_ROOT / fixed
                    if candidate.exists():
                        continue
                    # A pattern like ".../test_build_tool_conformance_*.py"
                    # leaves a partial filename; check its directory instead.
                    self.assertTrue(
                        candidate.parent.is_dir(),
                        f"neither {candidate} nor its parent exists",
                    )

    # -- registry <-> workflow agreement -----------------------------------

    def test_every_job_scoped_gate_names_a_real_job(self) -> None:
        for gate_id, gate in self.gates.items():
            if gate.get("scope", "job") != "job":
                continue
            with self.subTest(gate=gate_id):
                self.assertIn(
                    gate_id,
                    self.job_keys,
                    f"gate {gate_id} does not match any job key in ci.yml",
                )

    def test_every_job_scoped_gate_is_wired_into_its_job(self) -> None:
        for gate_id, gate in self.gates.items():
            if gate.get("scope", "job") != "job":
                continue
            expected = f"if: needs.detect.outputs.{output_name(gate_id)} == 'true'"
            with self.subTest(gate=gate_id):
                self.assertIn(
                    expected,
                    self.workflow,
                    f"job {gate_id} does not gate itself on {output_name(gate_id)}",
                )

    def test_every_gate_is_declared_as_a_detect_output(self) -> None:
        declared = set(FLAG_DECLARATION.findall(self.workflow))
        for gate_id in self.gates:
            with self.subTest(gate=gate_id):
                self.assertIn(
                    output_name(gate_id),
                    declared,
                    f"detect does not expose {output_name(gate_id)} as an output",
                )

    def test_every_referenced_flag_comes_from_a_gate(self) -> None:
        # The reverse direction: an `if:` naming a flag no gate produces
        # evaluates to "" and the job never runs.
        known = {output_name(gate_id) for gate_id in self.gates}
        for flag in set(FLAG_REFERENCE.findall(self.workflow)):
            with self.subTest(flag=flag):
                self.assertIn(
                    flag,
                    known,
                    f"ci.yml references {flag}, which no registry gate produces",
                )

    def test_every_step_scoped_gate_is_used_somewhere(self) -> None:
        referenced = set(FLAG_REFERENCE.findall(self.workflow))
        for gate_id, gate in self.gates.items():
            if gate.get("scope", "job") != "step":
                continue
            with self.subTest(gate=gate_id):
                self.assertIn(
                    output_name(gate_id),
                    referenced,
                    f"step gate {gate_id} is declared but never used",
                )

    def test_forme_host_setup_uses_the_downloaded_worker_plan(self) -> None:
        download = self.workflow.index("- name: Download build plan")
        selector = self.workflow.index("- name: Select Forme host setup for this shard")
        windows_selector = self.workflow.index(
            "- name: Select Forme MSVC setup for this worker"
        )
        python_setup = self.workflow.index("- name: Set up Python\n")
        cgroup_setup = self.workflow.index(
            "- name: Delegate Forme sandbox cgroup v2 root"
        )
        msvc_setup = self.workflow.index(
            "- name: Set up MSVC (Lua + C/C++ + Venture + LANG)"
        )
        package_build = self.workflow.index("- name: Build and test affected packages")
        self.assertLess(download, selector)
        self.assertLess(selector, cgroup_setup)
        self.assertLess(python_setup, windows_selector)
        self.assertLess(windows_selector, msvc_setup)
        self.assertLess(msvc_setup, package_build)
        self.assertLess(cgroup_setup, package_build)
        self.assertIn(
            "forme_ci_setup_selector.py", self.workflow[selector:cgroup_setup]
        )
        self.assertIn("python3 -I code/scripts/forme_ci_setup_selector.py", self.workflow[selector:cgroup_setup])
        self.assertIn(
            "steps.forme-host-setup.outputs.linux_cgroup_required == 'true'",
            self.workflow[cgroup_setup:package_build],
        )
        self.assertIn(
            "steps.forme-windows-host-setup.outputs.windows_msvc_required == 'true'",
            self.workflow[windows_selector:package_build],
        )
        windows_selection = self.workflow[windows_selector:msvc_setup]
        self.assertIn("python -I code/scripts/forme_ci_setup_selector.py", windows_selection)
        self.assertIn("needs.detect.outputs.run_build_windows_os_suites == 'true'", windows_selection)
        self.assertIn("needs.detect.outputs.run_build_windows_recipes == 'true'", windows_selection)
        self.assertIn(
            "needs.detect.outputs.run_build_linux_os_suites == 'true'",
            self.workflow[cgroup_setup:package_build],
        )
        self.assertIn("sudo mkdir -p", self.workflow[cgroup_setup:package_build])
        self.assertIn("run: python code/scripts/setup_msvc_dev_cmd.py --arch x64",
                      self.workflow[msvc_setup:package_build])

    def test_gated_jobs_depend_on_detect(self) -> None:
        # `if: needs.detect.outputs.…` without `needs: detect` is a workflow
        # error, but an easy one to introduce when adding a job by copy-paste.
        for gate_id, gate in self.gates.items():
            if gate.get("scope", "job") != "job":
                continue
            body = self._job_body(gate_id)
            with self.subTest(gate=gate_id):
                self.assertIn("needs: detect", body, f"job {gate_id} lacks `needs: detect`")

    def test_ci_gate_requires_every_gated_job(self) -> None:
        # A gated job that is not in ci-gate's needs list can fail without
        # failing the one required status check.
        body = self._job_body("ci-gate")
        for gate_id, gate in self.gates.items():
            if gate.get("scope", "job") != "job":
                continue
            with self.subTest(gate=gate_id):
                self.assertIn(gate_id, body, f"ci-gate does not depend on {gate_id}")

    def test_rust_grammar_job_runs_generators_and_checks_committed_artifacts(self) -> None:
        # A wired gate that merely builds grammar-tools would still pass with
        # a stale _grammar.rs. Pin the actual source-to-artifact assertion.
        body = self._job_body("rust-grammar-regen-check")
        self.assertIn("for stem in macrooct nib", body)
        for artifact in (
            "code/packages/rust/macrooct-lexer/src/_grammar.rs",
            "code/packages/rust/nib-lexer/src/_grammar.rs",
            "code/packages/rust/nib-parser/src/_grammar.rs",
        ):
            self.assertIn(artifact, body)
        self.assertIn("exit 1", body)

    def test_swift_grammar_job_runs_the_embedded_grammar_drift_guard(self) -> None:
        # A wired gate that only builds grammar-tools would pass with a stale
        # _Grammar.swift. Pin the actual source-to-artifact assertion.
        body = self._job_body("swift-grammar-regen-check")
        self.assertIn("regen-embedded-grammars.sh --check", body)
        self.assertIn("exit 1", body)

    def test_forme_release_installs_browser_runtime_without_disabling_sandbox(self) -> None:
        body = self._job_body("forme-release-platform")
        self.assertIn("install-dependencies: true", body)
        self.assertIn("chrome_sandbox", body)
        self.assertIn("24beb85e4149c65db5bf40fa307721143d0883ab8952e60dde1158606f644dee", body)
        self.assertIn("test ! -L", body)
        self.assertIn("sha256sum", body)
        self.assertIn("install -o root -g root -m 0755", body)
        self.assertIn("chmod 4755", body)
        self.assertIn("CHROME_DEVEL_SANDBOX:", body)
        self.assertIn("/usr/local/sbin/forme-chrome-sandbox", body)
        self.assertNotIn("--no-sandbox", body)
        self.assertNotIn("--disable-setuid-sandbox", body)
        self.assertNotIn("apparmor_restrict_unprivileged_userns", body)

    def test_forme_release_runs_every_supported_host_and_composes_one_verdict(self) -> None:
        body = self._job_body("forme-release-platform")
        for host, runner in (
            ("linux", "ubuntu-24.04"),
            ("windows", "windows-latest"),
        ):
            self.assertIn(f"host: {host}", body)
            self.assertIn(f"os: {runner}", body)
        # macOS is a deferred host until the native desktop app ships, so the
        # strategy block must be EXACTLY the two supported (host, runner)
        # pairs and the job must run on the matrix runner. Pinning the whole
        # block as text (rather than searching for forbidden spellings) rejects
        # every other shape too: another host, a flow-style or quoted entry, a
        # new axis, an `exclude`, or a hard-coded macOS `runs-on`. The workflow
        # keeps the disabled macOS entry as a comment, so comments are dropped.
        active = "\n".join(
            line for line in body.splitlines() if not line.lstrip().startswith("#")
        )
        strategy = active[active.index("    strategy:\n") : active.index("    runs-on:")]
        self.assertEqual(
            strategy,
            "    strategy:\n"
            "      fail-fast: false\n"
            "      matrix:\n"
            "        include:\n"
            "          - host: linux\n"
            "            os: ubuntu-24.04\n"
            "          - host: windows\n"
            "            os: windows-latest\n",
        )
        # The slice above is only meaningful for the job's REAL strategy, so
        # require exactly one `strategy:` and one `runs-on` anywhere in the job
        # (counted on the raw body, with no colon, so `"runs-on":` spellings and
        # block-scalar decoys that imitate the pinned text are caught too).
        self.assertEqual(body.count("strategy:"), 1)
        self.assertEqual(body.count("runs-on"), 1)
        self.assertIn("\n    runs-on: ${{ matrix.os }}\n", active)
        self.assertIn("test_forme_spec_map.py", body)
        self.assertIn("build-products", body)
        self.assertIn("quality:release", body)
        self.assertIn(
            "FORME_INSTALLED_CHROME_VERSION: ${{ steps.chrome.outputs.chrome-version }}",
            body,
        )
        self.assertIn("forme_release_gate.py attest", body)
        self.assertNotIn("forme-release-security-review.json", body)
        self.assertIn("actions/setup-python@5fda3b95a4ea91299a34e894583c3862153e4b97", body)
        self.assertIn("python-version: '3.13.7'", body)
        self.assertIn("toolchain: '1.95.0'", body)
        self.assertIn("Set up MSVC for the native Windows product", body)
        self.assertIn("if: runner.os == 'Windows'", body)
        self.assertIn("python code/scripts/setup_msvc_dev_cmd.py --arch x64", body)
        self.assertIn("Grant pinned Chrome read/execute to Windows AppContainers", body)
        self.assertIn("RUNNER_TOOL_CACHE", body)
        self.assertIn("ReparsePoint", body)
        self.assertIn("-ErrorAction Stop", body)
        self.assertIn("fsutil.exe file queryfileid", body)
        self.assertIn("fsutil.exe hardlink list", body)
        self.assertIn("/remove:g", body)
        self.assertIn("*S-1-15-2-1:RX", body)
        self.assertIn("*S-1-15-2-1:(OI)(CI)RX", body)
        self.assertIn("RawSecurityDescriptor", body)
        self.assertIn("CommonAce", body)
        self.assertIn("GetSecurityDescriptorBinaryForm()", body)
        self.assertIn("InheritOnly", body)
        self.assertIn("IsCallback", body)
        self.assertIn("CompoundAce", body)
        self.assertIn("unexpected Windows Chrome AppContainer ACE form", body)
        self.assertIn("unexpected Windows Chrome AppContainer rights", body)
        self.assertIn("D:(A;OICIIO;0x1200a9;;;S-1-15-2-1)", body)
        self.assertIn("D:(A;ID;0x1200a9;;;S-1-15-2-1)", body)
        self.assertIn("D:(A;;GA;;;S-1-15-2-1)", body)
        self.assertIn("ReadAndExecute", body)
        self.assertIn("Windows Chrome tree identity changed during ACL preparation", body)
        self.assertIn("Windows Chrome ancestor identity changed during ACL preparation", body)
        self.assertIn("Windows Chrome file has an unexpected hardlink identity", body)
        release_paths = self.gates["forme-release-platform"]["paths"]
        self.assertIn("code/scripts/setup_msvc_dev_cmd.py", release_paths)
        self.assertIn("code/scripts/tests/test_setup_msvc_dev_cmd.py", release_paths)
        verdict = self._job_body("forme-release-verdict")
        self.assertIn("pattern: forme-release-*", verdict)
        self.assertIn("forme_release_gate.py verdict", verdict)
        self.assertIn("actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333", verdict)
        final_gate = self._job_body("ci-gate")
        self.assertIn("forme-release-platform", final_gate)
        self.assertIn("forme-release-verdict", final_gate)

    def test_neutral_oracles_run_whenever_contracts_are_selected(self) -> None:
        body = self._job_body("contracts")
        self.assertIn("\n    steps:\n", body)
        job_header = body.split("\n    steps:\n", 1)[0]
        self.assertEqual(
            re.findall(r"(?m)^    if:.*$", job_header),
            ["    if: needs.detect.outputs.contracts_required == 'true'"],
        )

        marker = "      - name: Verify repo-wide metadata contracts\n"
        self.assertEqual(body.count(marker), 1, "metadata step must be unique")
        step = body.split(marker, 1)[1].split("\n      - name:", 1)[0]
        self.assertIn("        run: |\n", step)
        self.assertNotRegex(step.split("        run: |\n", 1)[0], r"(?m)^        if:")
        commands = (
            "python3 code/scripts/commonmark_conformance.py",
            "python3 -m unittest discover -s code/scripts/tests -p 'test_commonmark_conformance.py'",
            "python3 code/scripts/geometry2d_conformance.py",
            "python3 -m unittest discover -s code/scripts/tests -p 'test_geometry2d_conformance.py'",
            "python3 code/scripts/bezier2d_flattening_conformance.py",
            "python3 -m unittest discover -s code/scripts/tests -p 'test_bezier2d_flattening_conformance.py'",
            "python3 code/scripts/starlark_opcode_provider_conformance.py",
            "python3 -m unittest discover -s code/scripts/tests -p 'test_starlark_opcode_provider_conformance.py'",
            "python3 code/scripts/compiler_ir_conformance.py",
            "python3 -m unittest discover -s code/scripts/tests -p 'test_compiler_ir_conformance.py'",
        )
        lines = step.split("        run: |\n", 1)[1].splitlines()
        self.assertNotRegex(
            "\n".join(lines), r"(?m)^\s*(?:if|case|while|until)\b"
        )
        for command in commands:
            with self.subTest(command=command):
                self.assertEqual(lines.count(f"          {command}"), 1)

    def _job_body(self, job_id: str) -> str:
        """Return the ci.yml text of one job, from its key to the next job key."""
        start = self.jobs_section.index(f"\n  {job_id}:\n")
        remainder = self.jobs_section[start + 1 :]
        following = JOB_KEY.search(remainder, pos=1)
        return remainder if following is None else remainder[: following.start()]


if __name__ == "__main__":
    unittest.main()
