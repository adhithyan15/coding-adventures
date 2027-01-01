"""Tests for the Engram release payload helpers."""

from __future__ import annotations

import inspect
import os
import plistlib
import shutil
import struct
import sys
import tempfile
import unittest
import unittest.mock
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import engram_release  # noqa: E402


COMMIT = "a" * 40
REPOSITORY_ROOT = Path(__file__).resolve().parents[3]
WORKFLOW = REPOSITORY_ROOT / ".github" / "workflows" / "release-engram.yml"


class WorkflowTests(unittest.TestCase):
    def test_pull_request_validation_does_not_share_publication_concurrency(self) -> None:
        workflow = WORKFLOW.read_text(encoding="utf-8")

        self.assertIn("format('release-engram-pr-{0}'", workflow)
        self.assertIn("'release-engram-publish'", workflow)
        self.assertIn("cancel-in-progress: false", workflow)

    def test_flutter_is_pinned_like_every_other_lane(self) -> None:
        # The unpinned stable channel moved to a Flutter whose AOT snapshotter
        # aborts macOS builds; a release must build with the Flutter that
        # ci.yml tests (via our checksum-verified first-party installer).
        workflow = WORKFLOW.read_text(encoding="utf-8")
        ci = (REPOSITORY_ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
        installer = (
            REPOSITORY_ROOT / "code" / "scripts" / "ci" / "install_flutter.py"
        ).read_text(encoding="utf-8")

        self.assertIn("code/scripts/ci/install_flutter.py", workflow)
        self.assertNotIn("subosito/flutter-action@", workflow)
        self.assertIn('VERSION = "3.44.0"', installer)
        self.assertIn("flutter-version: '3.44.0'", ci)

    def test_windows_unzip_bootstrap_is_scoped_and_precedes_flutter(self) -> None:
        workflow = WORKFLOW.read_text(encoding="utf-8")
        bootstrap_name = "Make unzip available to Flutter (Windows)"
        bootstrap = _step(workflow, bootstrap_name)

        self.assertIn("if: matrix.platform == 'windows'", bootstrap)
        self.assertIn("cygpath -w --", bootstrap)
        self.assertIn("Expand-Archive -LiteralPath $env:ENGRAM_UNZIP_ARCHIVE", bootstrap)
        self.assertIn(">> \"$GITHUB_PATH\"", bootstrap)
        self.assertIn("Compress-Archive", bootstrap)
        self.assertLess(workflow.index(f"- name: {bootstrap_name}"), workflow.index("- name: Set up Flutter"))


def _step(workflow: str, name: str) -> str:
    """The text of one workflow step, from its ``- name:`` to the next one.

    Plain text rather than a YAML parse: the release lane's tests run on the
    standard library alone, and what is pinned here is the shell a step runs,
    which YAML would hand back as one opaque string anyway.
    """

    start = workflow.index(f"- name: {name}\n")
    end = workflow.find("\n      - name: ", start + 1)
    return workflow[start:] if end == -1 else workflow[start:end]


class ComposeLinuxStateGateTests(unittest.TestCase):
    """The Compose Linux leg runs the shared upgrade/corrupt-recovery gate.

    mosaic-release-state-gate-v1.md, "How an app adopts the gate", step 3:
    materialize the committed fixture into the backend's REAL state path,
    launch the extracted payload, `verify`; then garbage, a probe, a relaunch,
    `verify-quarantine`. Each assertion pins one way the step could go on
    passing while checking nothing.
    """

    STEP = "Verify upgrade and corrupt-state recovery on the Linux payload"

    def setUp(self) -> None:
        self.workflow = WORKFLOW.read_text(encoding="utf-8")
        self.step = _step(self.workflow, self.STEP)

    def test_runs_only_on_the_linux_leg_of_the_compose_job(self) -> None:
        compose_job = self.workflow[
            self.workflow.index("  build-compose:\n") : self.workflow.index("  build-swiftui:\n")
        ]
        self.assertIn(self.STEP, compose_job)
        self.assertIn("if: matrix.platform == 'linux'", self.step)

    def test_runs_after_archiving_and_before_upload(self) -> None:
        # It launches the ARCHIVED payload, so it must follow the archive step,
        # and a failure should stop an unverified payload being uploaded.
        archive = self.workflow.index("- name: Archive the artifact for publication\n")
        gate = self.workflow.index(f"- name: {self.STEP}\n")
        upload = self.workflow.index("- name: Upload the Compose payload\n")
        self.assertLess(archive, gate)
        self.assertLess(gate, upload)

    def test_launches_the_extracted_payload_not_the_build_tree(self) -> None:
        self.assertIn("engram_release.py compose-name", self.step)
        self.assertIn('unzip -q "$archive"', self.step)
        self.assertIn("-path '*/bin/engram_app' -perm -111", self.step)
        self.assertNotIn("build/compose/binaries", self.step)

    def test_state_lives_where_the_shipped_host_looks(self) -> None:
        # The generated Compose host resolves
        # $XDG_DATA_HOME/<package name>/mosaic-state.v1.json on Linux. Handing
        # it a path through MOSAIC_APP_STATE_PATH would test an override no
        # user sets, so that variable is UNSET, not set.
        self.assertIn('state="$state_root/engram-app/mosaic-state.v1.json"', self.step)
        self.assertIn('XDG_DATA_HOME="$state_root"', self.step)
        self.assertIn("env -u MOSAIC_APP_LIBRARY -u MOSAIC_APP_STATE_PATH", self.step)
        self.assertIn("(cd / &&", self.step)

    def test_runs_every_half_of_the_gate_in_order(self) -> None:
        materialize = self.step.index(
            'python "$gate" materialize --fixture "$fixture" --output "$state"'
        )
        upgrade = self.step.index("launch upgrade")
        verify = self.step.index('python "$gate" verify --fixture "$fixture" --state "$state"')
        garbage = self.step.index("> \"$state\"")
        probe = self.step.index('cp "$state" "$probe"')
        recovery = self.step.index("launch recovery")
        quarantine = self.step.index(
            'python "$gate" verify-quarantine --app engram --state "$state" --probe "$probe"'
        )
        self.assertEqual(
            [materialize, upgrade, verify, garbage, probe, recovery, quarantine],
            sorted([materialize, upgrade, verify, garbage, probe, recovery, quarantine]),
        )
        self.assertIn('gate="code/scripts/mosaic_release_state_gate.py"', self.step)
        self.assertIn(
            'fixture="code/programs/mosaic/engram-app/fixtures/release-upgrade-v0.4.0.json"',
            self.step,
        )

    def test_a_launch_must_still_be_running_when_the_timeout_fires(self) -> None:
        self.assertIn('run-under-xvfb.sh" timeout 15s "$launcher"', self.step)
        self.assertIn('if [[ "$status" -ne 124 ]]; then', self.step)
        # The log is shown as plain text and the runtime-unavailable report
        # fails the step, both in the shared script rather than inline.
        self.assertIn('code/scripts/mosaic-release-check-log.sh" \\\n', self.step)
        self.assertNotIn("Mosaic Rust runtime unavailable", self.step)
        self.assertIn("set -euo pipefail", self.step)

    def test_no_expression_is_interpolated_into_the_shell(self) -> None:
        run = self.step[self.step.index("run: |") :]
        self.assertNotIn("${{", run)

    def test_the_runner_has_what_the_gate_launches_with(self) -> None:
        compose_job = self.workflow[
            self.workflow.index("  build-compose:\n") : self.workflow.index("  build-swiftui:\n")
        ]
        self.assertIn("apt-install.sh libcairo2-dev xvfb unzip", compose_job)

    def test_a_change_to_what_the_gate_depends_on_runs_this_lane(self) -> None:
        paths = self.workflow[
            self.workflow.index("    paths:\n") : self.workflow.index("  workflow_dispatch:\n")
        ]
        for path in (
            "code/scripts/mosaic_release_state_gate.py",
            "code/scripts/run-under-xvfb.sh",
            "code/packages/rust/mosaic-app-bindings/templates/compose/**",
            "code/programs/mosaic/engram-app/**",
        ):
            self.assertIn(f"      - {path}\n", paths)


def _job(workflow: str, name: str) -> str:
    """The text of one job, from ``  <name>:`` to the next top-level job."""

    start = workflow.index(f"\n  {name}:\n") + 1
    following = [
        index
        for index in (workflow.find(f"\n  {other}:\n", start) for other in _JOBS)
        if index > start
    ]
    return workflow[start : min(following)] if following else workflow[start:]


_JOBS = (
    "validate",
    "build-web",
    "build-desktop",
    "build-compose",
    "build-swiftui",
    "build-flutter",
    "build-qt",
    "build-xaml",
    "publish",
)

FIXTURE_LINE = (
    'fixture="code/programs/mosaic/engram-app/fixtures/release-upgrade-v0.4.0.json"'
)
POWERSHELL_FIXTURE_LINE = (
    "$fixture = 'code/programs/mosaic/engram-app/fixtures/release-upgrade-v0.4.0.json'"
)


class EveryPayloadStateGateTests(unittest.TestCase):
    """Every Engram payload whose host writes the envelope runs the gate.

    mosaic-release-state-gate-v1.md, "Engram's release lane". Compose Linux
    is pinned in detail above; this pins the other seven, each against the
    launcher its runner needs and the live path its host really resolves.
    """

    # (job, step, leg condition or None, live state path as written, launcher)
    BASH_MACOS = (
        (
            "build-compose",
            "Verify upgrade and corrupt-state recovery on the macOS payload",
            "if: matrix.platform == 'macos'",
            'state="$HOME/Library/Application Support/engram-app/mosaic-state.v1.json"',
            'bash "$launcher" 15 "$work/launch-$name.log" "$app"',
        ),
        (
            "build-swiftui",
            "Verify upgrade and corrupt-state recovery on the SwiftUI payload",
            None,
            'state="$HOME/Library/Application Support/engram-app/mosaic-state.v1.json"',
            'bash "$launcher" 10 "$work/launch-$name.log" "$app"',
        ),
        (
            "build-flutter",
            "Verify upgrade and corrupt-state recovery on the macOS payload",
            "if: matrix.platform == 'macos'",
            'state="$state_home/Library/Application Support/engram-app/mosaic-state.v1.json"',
            'bash "$launcher" 15 "$work/launch-$name.log" "$app"',
        ),
        (
            "build-qt",
            "Verify upgrade and corrupt-state recovery on the Qt payload",
            None,
            'state="$HOME/Library/Application Support/Engram/engram-app/mosaic-state.v1.json"',
            'bash "$launcher" 10 "$work/launch-$name.log" "$app"',
        ),
    )
    POWERSHELL_WINDOWS = (
        ("build-compose", "compose"),
        ("build-flutter", "flutter"),
    )
    WINDOWS_STEP = "Verify upgrade and corrupt-state recovery on the Windows payload"

    def setUp(self) -> None:
        self.workflow = WORKFLOW.read_text(encoding="utf-8")

    def _gate(self, job: str, step: str) -> tuple[str, str]:
        text = _job(self.workflow, job)
        return text, _step(text, step)

    def _assert_in_order(self, step: str, needles: list[str]) -> None:
        positions = [step.index(needle) for needle in needles]
        self.assertEqual(positions, sorted(positions), needles)

    def _assert_between_archive_and_upload(self, job_text: str, step_name: str) -> None:
        archive = job_text.index("- name: Archive the artifact for publication\n")
        gate = job_text.index(f"- name: {step_name}\n")
        upload = job_text.index("- name: Upload the ")
        self.assertLess(archive, gate)
        self.assertLess(gate, upload)

    def test_each_macos_payload_runs_both_halves_through_the_shared_launcher(self) -> None:
        for job, name, condition, state, launch in self.BASH_MACOS:
            job_text, step = self._gate(job, name)
            with self.subTest(job=job):
                self._assert_between_archive_and_upload(job_text, name)
                if condition is not None:
                    self.assertIn(condition, step)
                self.assertIn("set -euo pipefail", step)
                self.assertIn(FIXTURE_LINE, step)
                self.assertIn(
                    'launcher="$GITHUB_WORKSPACE/code/scripts/mosaic-release-launch.sh"', step
                )
                self.assertIn("env -u MOSAIC_APP_LIBRARY -u MOSAIC_APP_STATE_PATH", step)
                self.assertIn(state, step)
                self.assertIn(launch, step)
                self.assertIn("engram_release.py payload-name", step)
                self.assertIn('unzip -q "$archive"', step)
                self.assertIn("-mindepth 2 -maxdepth 2 -type d -name '*.app'", step)
                self.assertNotIn("${{", step[step.index("run: |") :])
                self._assert_in_order(
                    step,
                    [
                        'python "$gate" materialize --fixture "$fixture" --output "$state"',
                        "launch upgrade",
                        'python "$gate" verify --fixture "$fixture" --state "$state"',
                        "printf 'invalid Engram state\\n' > \"$state\"",
                        'cp "$state" "$probe"',
                        "launch recovery",
                        (
                            'python "$gate" verify-quarantine --app engram'
                            ' --state "$state" --probe "$probe"'
                        ),
                    ],
                )

    def test_flutter_on_macos_follows_the_app_into_its_sandbox_container(self) -> None:
        _, step = self._gate(
            "build-flutter", "Verify upgrade and corrupt-state recovery on the macOS payload"
        )
        self.assertIn("PlistBuddy -c 'Print :CFBundleIdentifier'", step)
        self.assertIn('codesign -d --entitlements - "$app"', step)
        self.assertIn("*com.apple.security.app-sandbox*", step)
        self.assertIn('state_home="$HOME/Library/Containers/$bundle_id/Data"', step)
        self.assertIn('state_home="$HOME"', step)
        # The bundle id becomes a path, so it is checked before use.
        self.assertIn('if [[ ! "$bundle_id" =~ ^[A-Za-z0-9][A-Za-z0-9.-]*$ ]]; then', step)
        # macOS must create the container before the gate writes into it.
        self._assert_in_order(step, ["launch container", "clear_state\n", "materialize"])

    def test_flutter_on_linux_runs_like_compose_on_linux(self) -> None:
        job_text, step = self._gate(
            "build-flutter", "Verify upgrade and corrupt-state recovery on the Linux payload"
        )
        self._assert_between_archive_and_upload(
            job_text, "Verify upgrade and corrupt-state recovery on the Linux payload"
        )
        self.assertIn("if: matrix.platform == 'linux'", step)
        self.assertIn('state="$state_root/engram-app/mosaic-state.v1.json"', step)
        self.assertIn('XDG_DATA_HOME="$state_root"', step)
        self.assertIn('run-under-xvfb.sh" timeout 15s "$launcher"', step)
        self.assertIn('if [[ "$status" -ne 124 ]]; then', step)
        self.assertIn("-mindepth 3 -maxdepth 3 -type f -perm -111", step)
        self.assertIn("env -u MOSAIC_APP_LIBRARY -u MOSAIC_APP_STATE_PATH", step)
        self._assert_in_order(
            step,
            [
                'python "$gate" materialize',
                "launch upgrade",
                'python "$gate" verify --fixture',
                "launch recovery",
                'python "$gate" verify-quarantine --app engram',
            ],
        )
        self.assertIn("libglu1-mesa pkg-config xvfb unzip", job_text)

    def test_each_windows_payload_runs_both_halves_through_the_shared_launcher(self) -> None:
        for job, backend in self.POWERSHELL_WINDOWS:
            job_text, step = self._gate(job, self.WINDOWS_STEP)
            with self.subTest(job=job):
                self._assert_between_archive_and_upload(job_text, self.WINDOWS_STEP)
                self.assertIn("if: matrix.platform == 'windows'", step)
                self.assertIn("shell: pwsh", step)
                self.assertIn("$ErrorActionPreference = 'Stop'", step)
                self.assertIn(POWERSHELL_FIXTURE_LINE, step)
                self.assertIn(f"--backend {backend} --version $env:RELEASE_VERSION", step)
                self.assertIn("$launcher = 'code/scripts/mosaic-release-launch.ps1'", step)
                self.assertIn("-ExePath $executable -Seconds 15 -Label $Name", step)
                self.assertIn("Remove-Item Env:MOSAIC_APP_LIBRARY", step)
                self.assertIn("Remove-Item Env:MOSAIC_APP_STATE_PATH", step)
                self.assertIn(
                    "$state = Join-Path $env:LOCALAPPDATA 'engram-app/mosaic-state.v1.json'", step
                )
                self.assertNotIn("${{", step[step.index("run: |") :])
                # Every native command's status is checked: PowerShell does not
                # stop on a failing exe by itself.
                self.assertEqual(step.count("python $gate"), step.count("throw 'The Windows")
                                 + step.count("throw 'Could not materialize"))
                self._assert_in_order(
                    step,
                    [
                        "python $gate materialize --fixture $fixture --output $state",
                        "Invoke-Launch 'upgrade'",
                        "python $gate verify --fixture $fixture --state $state",
                        "invalid Engram state",
                        "Copy-Item $state $probe",
                        "Invoke-Launch 'recovery'",
                        "python $gate verify-quarantine --app engram --state $state --probe $probe",
                    ],
                )

    def test_compose_windows_launches_the_engram_app_exe(self) -> None:
        _, step = self._gate("build-compose", self.WINDOWS_STEP)
        self.assertIn("-Filter 'engram_app.exe'", step)
        self.assertIn("$env:JAVA_TOOL_OPTIONS = '-Dmosaic.app.debug=true'", step)

    def test_xaml_gates_recovery_only_and_says_why(self) -> None:
        job_text = _job(self.workflow, "build-xaml")
        name = "Verify corrupt-state recovery on the XAML payload"
        step = _step(job_text, name)
        archive = job_text.index("- name: Verify the payload the archiver would publish\n")
        self.assertLess(archive, job_text.index(f"- name: {name}\n"))
        # The hand-written host's own path and format: no envelope, so no
        # materialize/verify -- that half is a named gap in the spec.
        self.assertIn(
            "$state = Join-Path ([Environment]::GetFolderPath('UserProfile'))"
            " '.engram/mosaic-snapshot.v1.json'",
            step,
        )
        self.assertNotIn("materialize", step)
        self.assertNotIn("--fixture", step)
        self.assertIn("Remove-Item Env:ENGRAM_SNAPSHOT_PATH", step)
        self.assertIn("*.runtimeconfig.json", step)
        # `archive-xaml` stages the publish output as `<root>/Engram/`, so the
        # runtimeconfig is two directories below the extraction point. A
        # one-level search found nothing on the first real Windows run.
        self.assertIn(
            "Get-ChildItem $unpacked -Directory | Get-ChildItem -Directory |", step
        )
        self.assertIn("-ExePath $executable -Seconds 15 -Label 'recovery'", step)
        self.assertIn(
            "python $gate verify-quarantine --app engram --state $state --probe $probe", step
        )
        self.assertIn("continue-on-error: true", job_text)

    def test_the_gated_payload_set_is_exactly_the_spec_table(self) -> None:
        # Seven envelope payloads here plus Compose Linux above; Electron and
        # web are named gaps. A new native job must either gate or be added
        # to the spec's gap table -- this count makes that a conscious edit.
        self.assertEqual(
            self.workflow.count("- name: Verify upgrade and corrupt-state recovery on the "), 8
        )
        self.assertEqual(self.workflow.count("- name: Verify corrupt-state recovery on the "), 1)
        self.assertNotIn("mosaic_release_state_gate", _job(self.workflow, "build-desktop"))
        self.assertNotIn("mosaic_release_state_gate", _job(self.workflow, "build-web"))

    def test_a_change_to_any_gated_host_template_runs_this_lane(self) -> None:
        paths = self.workflow[
            self.workflow.index("    paths:\n") : self.workflow.index("  workflow_dispatch:\n")
        ]
        for backend in ("compose", "flutter", "qt", "swiftui"):
            self.assertIn(
                f"      - code/packages/rust/mosaic-app-bindings/templates/{backend}/**\n", paths
            )

    def test_the_validate_job_runs_the_launcher_suite(self) -> None:
        self.assertIn("-p 'test_mosaic_release_launch.py'", _job(self.workflow, "validate"))


class PayloadNameTests(unittest.TestCase):
    def test_names_each_native_backend_like_its_archiver(self) -> None:
        for backend, platform, expected in (
            ("compose", "windows", "engram-compose-windows-v1.2.3.zip"),
            ("flutter", "linux", "engram-flutter-linux-v1.2.3.zip"),
            ("qt", "macos", "engram-qt-macos-v1.2.3.zip"),
            ("swiftui", "macos", "engram-swiftui-macos-v1.2.3.zip"),
            ("xaml", "windows", "engram-xaml-windows-v1.2.3.zip"),
        ):
            with self.subTest(backend=backend):
                self.assertEqual(
                    engram_release.PAYLOAD_NAMERS[backend]("1.2.3", platform), expected
                )

    def test_the_cli_prints_the_name(self) -> None:
        with unittest.mock.patch("builtins.print") as printed:
            status = engram_release.main(
                ["payload-name", "--backend", "flutter", "--version", "1.2.3", "--platform", "macos"]
            )
        self.assertEqual(status, 0)
        printed.assert_called_once_with("engram-flutter-macos-v1.2.3.zip")

    def test_the_cli_refuses_a_platform_the_backend_does_not_ship(self) -> None:
        status = engram_release.main(
            ["payload-name", "--backend", "qt", "--version", "1.2.3", "--platform", "linux"]
        )
        self.assertEqual(status, 1)

    def test_the_cli_refuses_an_unknown_backend(self) -> None:
        with self.assertRaises(SystemExit):
            engram_release.main(
                ["payload-name", "--backend", "electron", "--version", "1.2.3", "--platform", "linux"]
            )


class ValidateIdentifiersTests(unittest.TestCase):
    def test_accepts_a_matching_version_and_tag(self) -> None:
        engram_release.validate_identifiers("0.3.0", "engram-v0.3.0", COMMIT)

    def test_accepts_prerelease_and_build_metadata(self) -> None:
        engram_release.validate_identifiers("1.0.0-rc.1", "engram-v1.0.0-rc.1")
        engram_release.validate_identifiers("1.0.0+build.5", "engram-v1.0.0+build.5")

    def test_rejects_loose_versions(self) -> None:
        # A release tag is a permanent public identifier, so near-misses are
        # rejected rather than normalised.
        for version in ["1.2", "1.2.3.4", "01.2.3", "v1.2.3", "1.2.3 ", ""]:
            with self.subTest(version=version):
                with self.assertRaises(ValueError):
                    engram_release.validate_identifiers(
                        version, f"engram-v{version}"
                    )

    def test_rejects_a_tag_that_does_not_match_its_version(self) -> None:
        with self.assertRaises(ValueError):
            engram_release.validate_identifiers("0.3.0", "engram-v0.3.1")

    def test_rejects_another_products_tag_prefix(self) -> None:
        # Publishing an Engram payload under `task-app-v…` would be silently
        # wrong rather than obviously wrong, so the prefix is part of the check.
        with self.assertRaises(ValueError):
            engram_release.validate_identifiers("0.3.0", "task-app-v0.3.0")

    def test_rejects_a_short_or_malformed_commit(self) -> None:
        for commit in ["abc123", "z" * 40, "A" * 39]:
            with self.subTest(commit=commit):
                with self.assertRaises(ValueError):
                    engram_release.validate_identifiers(
                        "0.3.0", "engram-v0.3.0", commit
                    )

    def test_accepts_an_uppercase_commit(self) -> None:
        engram_release.validate_identifiers("0.3.0", "engram-v0.3.0", "A" * 40)


class ArtifactNamesTests(unittest.TestCase):
    def test_names_the_web_desktop_and_compose_payloads(self) -> None:
        # Spelled out rather than derived from the tables this asserts against,
        # so adding a payload has to be a deliberate edit here as well. The
        # publish job compares the files on disk to this set, and a list that
        # silently grew with its source would let a release ship a payload
        # nobody decided to ship.
        self.assertEqual(
            engram_release.artifact_names("0.4.0"),
            [
                "engram-web-v0.4.0.zip",
                "engram-desktop-linux-v0.4.0.AppImage",
                "engram-desktop-macos-v0.4.0.zip",
                "engram-desktop-windows-v0.4.0.exe",
                "engram-compose-linux-v0.4.0.zip",
                "engram-compose-macos-v0.4.0.zip",
                "engram-compose-windows-v0.4.0.zip",
                "engram-swiftui-macos-v0.4.0.zip",
                "engram-flutter-linux-v0.4.0.zip",
                "engram-flutter-macos-v0.4.0.zip",
                "engram-flutter-windows-v0.4.0.zip",
                "engram-qt-macos-v0.4.0.zip",
            ],
        )

    def test_desktop_names_match_the_declared_set(self) -> None:
        # The publish job asserts the files on disk equal `artifact_names`, so
        # a per-platform name that drifts from that list turns a successful
        # build into a failed release -- and vice versa, a release that quietly
        # ships less than it claims.
        declared = set(engram_release.artifact_names("0.4.0"))
        for platform in engram_release.DESKTOP_TARGETS:
            self.assertIn(
                engram_release.desktop_artifact_name("0.4.0", platform), declared
            )

    def test_compose_names_match_the_declared_set(self) -> None:
        # Same reasoning as the desktop names: the publish job asserts the files
        # on disk equal `artifact_names`, so a Compose payload named one way and
        # declared another turns a successful build into a failed release.
        declared = set(engram_release.artifact_names("0.4.0"))
        for platform in engram_release.COMPOSE_TARGETS:
            self.assertIn(
                engram_release.compose_artifact_name("0.4.0", platform), declared
            )

    def test_compose_ships_every_platform(self) -> None:
        # Electron alone would not demonstrate the thing Mosaic exists to prove:
        # that one declarative package yields real native apps everywhere. The
        # JVM makes Compose the cheapest breadth of the five native backends, so
        # a release missing a platform here is a gap worth failing on.
        self.assertEqual(
            sorted(engram_release.COMPOSE_TARGETS),
            ["linux", "macos", "windows"],
        )

    def test_compose_rejects_an_unknown_platform(self) -> None:
        with self.assertRaises(ValueError):
            engram_release.compose_artifact_name("0.4.0", "solaris")

    def test_macos_ships_a_zip_not_a_dmg(self) -> None:
        # Deliberate: signing and notarisation need credentials this build does
        # not have, and macOS refuses an unsigned dmg with an error that reads
        # like file corruption. A zip is honest about what it is.
        self.assertTrue(
            engram_release.desktop_artifact_name("0.4.0", "macos").endswith(".zip")
        )

    def test_rejects_an_unknown_platform(self) -> None:
        with self.assertRaises(ValueError):
            engram_release.desktop_artifact_name("0.4.0", "solaris")

    def test_rejects_an_invalid_version(self) -> None:
        with self.assertRaises(ValueError):
            engram_release.artifact_names("0.3")
        with self.assertRaises(ValueError):
            engram_release.desktop_artifact_name("0.3", "linux")


def _write_bundle(
    root: Path,
    *,
    index: bool = True,
    wasm: bool = True,
    assets: bool = True,
    empty_wasm: bool = False,
    root_absolute: bool = False,
) -> Path:
    """Build a web-bundle directory, optionally with a piece missing."""

    source = root / "dist"
    source.mkdir(parents=True, exist_ok=True)
    if index:
        href = "/assets/index-abc.js" if root_absolute else "./assets/index-abc.js"
        (source / "index.html").write_text(
            f'<!doctype html>\n<script type="module" src="{href}"></script>\n',
            encoding="utf-8",
        )
    if wasm:
        payload = b"" if empty_wasm else b"\x00asm\x01\x00\x00\x00"
        (source / engram_release.WASM_ENGINE).write_bytes(payload)
    if assets:
        (source / "assets").mkdir(exist_ok=True)
        (source / "assets" / "index-abc.js").write_text("export {}\n", encoding="utf-8")
    return source


class ArchiveWebTests(unittest.TestCase):
    def test_archives_a_complete_bundle(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = _write_bundle(root)
            output = engram_release.archive_web("0.3.0", COMMIT, source, root / "out")

            self.assertTrue(output.is_file())
            self.assertEqual(output.name, "engram-web-v0.3.0.zip")
            with zipfile.ZipFile(output) as archive:
                names = sorted(archive.namelist())
                # Directories are stored explicitly. Without an entry of their
                # own an EMPTY directory is dropped in silence, and a macOS
                # `.app` bundle can need one to be well-formed.
                self.assertEqual(
                    names,
                    [
                        "engram-web-v0.3.0/SOURCE_COMMIT",
                        "engram-web-v0.3.0/assets/",
                        "engram-web-v0.3.0/assets/index-abc.js",
                        "engram-web-v0.3.0/engram_engine.wasm",
                        "engram-web-v0.3.0/index.html",
                    ],
                )
                self.assertEqual(
                    archive.read("engram-web-v0.3.0/SOURCE_COMMIT").decode(),
                    f"{COMMIT}\n",
                )

    def test_refuses_a_bundle_without_the_engine(self) -> None:
        # The case that matters most: a Vite build succeeds whether or not the
        # engine reached dist/, so this is a runtime failure hiding behind a
        # green build — the user gets an app that cannot import a deck.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = _write_bundle(root, wasm=False)
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_web("0.3.0", COMMIT, source, root / "out")
            self.assertIn(engram_release.WASM_ENGINE, str(caught.exception))

    def test_refuses_an_empty_engine(self) -> None:
        # Present but zero-length would satisfy an existence check and fail at
        # load, which is expensive to diagnose in the wild.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = _write_bundle(root, empty_wasm=True)
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_web("0.3.0", COMMIT, source, root / "out")
            self.assertIn("empty", str(caught.exception))

    def test_refuses_a_bundle_without_an_entry_point_or_assets(self) -> None:
        for kwargs, expected in [
            ({"index": False}, "index.html"),
            ({"assets": False}, "assets"),
        ]:
            with self.subTest(**kwargs):
                with tempfile.TemporaryDirectory() as tmp:
                    root = Path(tmp)
                    source = _write_bundle(root, **kwargs)
                    with self.assertRaises(ValueError) as caught:
                        engram_release.archive_web(
                            "0.3.0", COMMIT, source, root / "out"
                        )
                    self.assertIn(expected, str(caught.exception))

    def test_refuses_a_bundle_that_only_works_at_a_domain_root(self) -> None:
        # The defect v0.3.0 shipped with. Vite defaults to `base: "/"`, so the
        # entry point referenced `/assets/index-HASH.js`. Served from any
        # subdirectory, index.html returns 200 and its script 404s: a blank page
        # that looks like a working deploy. Every other check here asks whether
        # a file is present; this one asks whether the references resolve.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = _write_bundle(root, root_absolute=True)
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_web("0.3.0", COMMIT, source, root / "out")
            message = str(caught.exception)
            self.assertIn("/assets/index-abc.js", message)
            self.assertIn("root of a domain", message)

    def test_accepts_relative_asset_references(self) -> None:
        # The corrected shape, so the guard cannot pass by rejecting everything.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = _write_bundle(root)
            engram_release.archive_web("0.3.0", COMMIT, source, root / "out")

    def test_refuses_a_source_directory_that_does_not_exist(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with self.assertRaises(ValueError):
                engram_release.archive_web(
                    "0.3.0", COMMIT, root / "nope", root / "out"
                )

    def test_refuses_a_bad_commit_before_writing_anything(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = _write_bundle(root)
            out_dir = root / "out"
            with self.assertRaises(ValueError):
                engram_release.archive_web("0.3.0", "abc", source, out_dir)
            # Validation happens first, so a rejected release leaves no partial
            # payload behind for a later step to pick up.
            self.assertFalse(out_dir.exists())

    def test_archive_is_reproducible(self) -> None:
        # Members are written in sorted order, so the same tree yields the same
        # bytes regardless of filesystem iteration order.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = _write_bundle(root)
            first = engram_release.archive_web("0.3.0", COMMIT, source, root / "a")
            second = engram_release.archive_web("0.3.0", COMMIT, source, root / "b")
            with zipfile.ZipFile(first) as one, zipfile.ZipFile(second) as two:
                self.assertEqual(one.namelist(), two.namelist())


# What a migrated Compose distribution carries, derived rather than written
# down.
#
# `_engine_stem_for` reads the manifest: a backend has migrated exactly when
# Engram stops overriding its generated host, so removing the Compose
# `[host_assets]` entry flips this from `engram_capi` to `mosaic_app`. #15089
# built that derivation and left Compose's answer deliberately unpinned in
# `test_the_expected_engine_is_read_from_the_manifest`, so this change would not
# fail a test arguing it should not happen — but the FIXTURES still hardcoded
# the retired name, and 18 failures plus 16 errors is what that looked like.
#
# Deriving it keeps these tests about layout and contents across a migration
# rather than turning them into tripwires for the PR performing one. Which
# engine is correct is pinned separately; nothing here makes that claim.
COMPOSE_STEM = engram_release._engine_stem_for("compose")
COMPOSE_ENGINE_FILENAMES = {
    "linux": f"lib{COMPOSE_STEM}.so",
    "macos": f"lib{COMPOSE_STEM}.dylib",
    "windows": f"{COMPOSE_STEM}.dll",
}


def _write_compose_dist(root: Path) -> Path:
    """A stand-in for what `createDistributable` leaves behind."""

    dist = root / "app" / "Engram.app" / "Contents"
    (dist / "app").mkdir(parents=True)
    (dist / "MacOS").mkdir(parents=True)
    (dist / "app" / "engram-host.jar").write_bytes(b"PK\x03\x04stub")
    (dist / "app" / COMPOSE_ENGINE_FILENAMES["macos"]).write_bytes(b"\xcf\xfa\xed\xfe")
    launcher = dist / "MacOS" / "Engram"
    launcher.write_text("#!/bin/sh\nexec java -jar app/engram-host.jar\n")
    launcher.chmod(0o755)
    return root / "app"


class ArchiveComposeTests(unittest.TestCase):
    def test_archives_a_distribution_under_a_named_root(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            output = engram_release.archive_compose(
                "0.4.0", "macos", dist, root / "out", COMMIT
            )

            self.assertEqual(output.name, "engram-compose-macos-v0.4.0.zip")
            with zipfile.ZipFile(output) as archive:
                names = archive.namelist()
                self.assertIn(
                    "engram-compose-macos-v0.4.0/Engram.app/Contents/app/"
                    + COMPOSE_ENGINE_FILENAMES["macos"],
                    names,
                )
                self.assertEqual(
                    archive.read(
                        "engram-compose-macos-v0.4.0/SOURCE_COMMIT"
                    ).decode(),
                    f"{COMMIT}\n",
                )

    def test_the_launcher_is_still_executable_after_a_round_trip(self) -> None:
        # The reason this uses `zipfile` rather than a shell command: whatever
        # archives the app has to carry the executable bits, or it extracts to
        # a bundle that cannot be launched -- a broken download that every
        # structural check passes. `ZipFile.write` puts the mode in
        # `external_attr`; this is the test that says so.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            output = engram_release.archive_compose(
                "0.4.0", "macos", dist, root / "out", COMMIT
            )
            member = "engram-compose-macos-v0.4.0/Engram.app/Contents/MacOS/Engram"
            with zipfile.ZipFile(output) as archive:
                mode = archive.getinfo(member).external_attr >> 16
            self.assertTrue(mode & 0o111, f"launcher lost its executable bit: {mode:o}")

    def test_refuses_a_distribution_with_no_engine(self) -> None:
        # The bug this repository has already shipped once in another form:
        # Gradle's `createDistributable` succeeds whether or not the engine was
        # copied in, so the app launches and then cannot open a deck. The shell
        # script's symbol check runs `nm`, which is skipped on Windows -- this
        # is the check that covers every platform.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            next(dist.rglob(COMPOSE_ENGINE_FILENAMES["macos"])).unlink()
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_compose(
                    "0.4.0", "macos", dist, root / "out", COMMIT
                )
            self.assertIn(COMPOSE_STEM, str(caught.exception))

    def test_refuses_an_empty_engine(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            next(dist.rglob(COMPOSE_ENGINE_FILENAMES["macos"])).write_bytes(b"")
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_compose(
                    "0.4.0", "macos", dist, root / "out", COMMIT
                )
            self.assertIn("empty", str(caught.exception))

    def test_accepts_the_engine_under_each_platform_name(self) -> None:
        # The filename differs per platform (`libengram_capi.so`,
        # `libengram_capi.dylib`, `engram_capi.dll`), so a check written against
        # one spelling would reject the other two -- turning a correct build
        # into a failed release.
        for filename in [
            COMPOSE_ENGINE_FILENAMES["linux"],
            COMPOSE_ENGINE_FILENAMES["macos"],
            COMPOSE_ENGINE_FILENAMES["windows"],
        ]:
            with self.subTest(filename=filename):
                with tempfile.TemporaryDirectory() as tmp:
                    root = Path(tmp)
                    dist = _write_compose_dist(root)
                    engine = next(dist.rglob(COMPOSE_ENGINE_FILENAMES["macos"]))
                    engine.rename(engine.with_name(filename))
                    engram_release.archive_compose(
                        "0.4.0", "macos", dist, root / "out", COMMIT
                    )

    def test_a_symlink_is_stored_as_a_link_not_as_its_targets_bytes(self) -> None:
        # The one that matters most. `ZipFile.write` opens the path, so a
        # symlink would be archived as its TARGET'S CONTENT under an innocuous
        # in-tree name -- and this archive is published as a public release
        # asset. One planted link would bake `.git/config` (which holds the
        # checkout token) into a download that looks entirely ordinary.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            secret = dist / "Engram.app" / "Contents" / "app" / "real.txt"
            secret.write_text("SENSITIVE\n", encoding="utf-8")
            link = secret.with_name("link.txt")
            link.symlink_to("real.txt")

            output = engram_release.archive_compose(
                "0.4.0", "macos", dist, root / "out", COMMIT
            )
            member = (
                "engram-compose-macos-v0.4.0/Engram.app/Contents/app/link.txt"
            )
            with zipfile.ZipFile(output) as archive:
                info = archive.getinfo(member)
                self.assertNotIn(b"SENSITIVE", archive.read(member))
                self.assertEqual(archive.read(member), b"real.txt")
            # S_IFLNK, so an extractor recreates a link rather than a file.
            self.assertEqual((info.external_attr >> 16) & 0o170000, 0o120000)

    def test_a_stored_symlink_extracts_as_a_symlink(self) -> None:
        # The mode bits above are only a claim about what an extractor will do.
        # This runs a real one and looks at the result.
        import shutil
        import subprocess

        if shutil.which("unzip") is None:
            self.skipTest("unzip is not installed")
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            target = dist / "Engram.app" / "Contents" / "app" / "real.txt"
            target.write_text("payload\n", encoding="utf-8")
            (target.with_name("link.txt")).symlink_to("real.txt")

            output = engram_release.archive_compose(
                "0.4.0", "macos", dist, root / "out", COMMIT
            )
            out = root / "extracted"
            out.mkdir()
            subprocess.run(
                ["unzip", "-q", str(output), "-d", str(out)], check=True
            )
            restored = (
                out
                / "engram-compose-macos-v0.4.0"
                / "Engram.app"
                / "Contents"
                / "app"
                / "link.txt"
            )
            self.assertTrue(restored.is_symlink(), "extracted as a plain file")
            self.assertEqual(restored.read_text(), "payload\n")

    def test_files_under_a_symlinked_directory_are_not_silently_dropped(self) -> None:
        # `rglob` does not descend into a symlinked directory, so following
        # links loses everything beneath one while still reporting success. A
        # macOS `.app` from jpackage bundles a runtime full of symlinked
        # directories, which is exactly this case.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            contents = dist / "Engram.app" / "Contents"
            (contents / "runtime").mkdir()
            (contents / "runtime" / "release").write_text("JAVA\n", encoding="utf-8")
            (contents / "Home").symlink_to("runtime")

            output = engram_release.archive_compose(
                "0.4.0", "macos", dist, root / "out", COMMIT
            )
            with zipfile.ZipFile(output) as archive:
                self.assertIn(
                    "engram-compose-macos-v0.4.0/Engram.app/Contents/Home",
                    archive.namelist(),
                )

    def test_refuses_a_symlink_pointing_outside_the_payload(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            (root / "secret.txt").write_text("SENSITIVE\n", encoding="utf-8")
            (dist / "Engram.app" / "escape.txt").symlink_to("../../secret.txt")

            with self.assertRaises(ValueError) as caught:
                engram_release.archive_compose(
                    "0.4.0", "macos", dist, root / "out", COMMIT
                )
            self.assertIn("escapes the payload", str(caught.exception))

    def test_refuses_an_absolute_symlink_target(self) -> None:
        # An absolute target cannot be right in a relocatable payload, and it
        # publishes the runner's filesystem layout in a public download.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            (root / "secret.txt").write_text("SENSITIVE\n", encoding="utf-8")
            (dist / "Engram.app" / "escape.txt").symlink_to(root / "secret.txt")

            with self.assertRaises(ValueError) as caught:
                engram_release.archive_compose(
                    "0.4.0", "macos", dist, root / "out", COMMIT
                )
            self.assertIn("absolute", str(caught.exception))

    def test_refuses_a_link_that_escapes_only_after_extraction(self) -> None:
        # The subtle one. `Contents/app/../../../evil` lands back inside the
        # BUILD tree (which has a directory above the distribution root), so a
        # check asking "where does this point now" accepts it. After extraction
        # the same link resolves outside the payload root, which is what the
        # reader actually gets. Verified end-to-end before this guard existed.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            (root / "evil.txt").write_text("EVIL\n", encoding="utf-8")
            (dist / "Engram.app" / "Contents" / "app" / "sneaky").symlink_to(
                "../../../../evil.txt"
            )

            with self.assertRaises(ValueError) as caught:
                engram_release.archive_compose(
                    "0.4.0", "macos", dist, root / "out", COMMIT
                )
            self.assertIn("escapes the payload", str(caught.exception))

    def test_refuses_a_symlink_target_a_windows_extractor_would_split(self) -> None:
        # The member NAME was checked for backslashes and the symlink TARGET was
        # not -- two halves of one hazard, written separately, one of them
        # missed. Under `posixpath` this target is a single harmless-looking
        # in-root component; an extractor that reads `\` as a separator lands on
        # `../evil.exe`, outside the payload.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            (dist / "Engram.app" / "winlink").symlink_to("..\\..\\..\\evil.exe")

            with self.assertRaises(ValueError) as caught:
                engram_release.archive_compose(
                    "0.4.0", "macos", dist, root / "out", COMMIT
                )
            self.assertIn("unsafe symlink target", str(caught.exception))

    def test_refuses_an_empty_or_control_character_symlink_target(self) -> None:
        for target in ["", "a\nb"]:
            with self.subTest(target=target):
                with tempfile.TemporaryDirectory() as tmp:
                    root = Path(tmp)
                    dist = _write_compose_dist(root)
                    try:
                        (dist / "Engram.app" / "odd").symlink_to(target)
                    except (OSError, ValueError):
                        self.skipTest("filesystem rejects this link target")
                    with self.assertRaises(ValueError) as caught:
                        engram_release.archive_compose(
                            "0.4.0", "macos", dist, root / "out", COMMIT
                        )
                    self.assertIn("unsafe symlink target", str(caught.exception))

    def test_refuses_members_that_collide_when_case_is_folded(self) -> None:
        # On the reader's macOS or Windows machine these are one file, and the
        # second silently overwrites the first -- a payload that loses a file on
        # extraction while every check here passes.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            app = dist / "Engram.app" / "Contents" / "app"
            (app / "Config.json").write_text("{}\n", encoding="utf-8")
            try:
                (app / "config.json").write_text("{}\n", encoding="utf-8")
            except OSError:
                self.skipTest("filesystem is case-insensitive")
            if not (app / "Config.json").exists() or len(
                list(app.glob("[Cc]onfig.json"))
            ) < 2:
                self.skipTest("filesystem is case-insensitive")

            with self.assertRaises(ValueError) as caught:
                engram_release.archive_compose(
                    "0.4.0", "macos", dist, root / "out", COMMIT
                )
            self.assertIn("case is folded", str(caught.exception))

    def test_refuses_a_lowercase_source_commit_too(self) -> None:
        # The guard was exact-case but the collision is not. On a case-sensitive
        # build filesystem these archive as two distinct members with no warning
        # at all -- quieter than the bug it replaced -- and collapse on the
        # downloader's machine, where the planted value wins.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            (dist / "source_commit").write_text(f"{'b' * 40}\n", encoding="utf-8")

            with self.assertRaises(ValueError) as caught:
                engram_release.archive_compose(
                    "0.4.0", "macos", dist, root / "out", COMMIT
                )
            self.assertIn("SOURCE_COMMIT", str(caught.exception))

    def test_a_nested_source_commit_is_still_allowed(self) -> None:
        # It does not collide with the one at the root, so refusing it would be
        # a false positive -- and a guard that rejects legitimate payloads
        # breaks the release just as surely as one that misses an attack.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            nested = dist / "Engram.app" / "Contents" / "app" / "SOURCE_COMMIT"
            nested.write_text("unrelated\n", encoding="utf-8")

            output = engram_release.archive_compose(
                "0.4.0", "macos", dist, root / "out", COMMIT
            )
            with zipfile.ZipFile(output) as archive:
                self.assertEqual(
                    archive.read("engram-compose-macos-v0.4.0/SOURCE_COMMIT").decode(),
                    f"{COMMIT}\n",
                )

    def test_refuses_a_payload_carrying_its_own_source_commit(self) -> None:
        # Two members with the same name: readers take the LAST, so a planted
        # SOURCE_COMMIT wins over the real one and the provenance guarantee is
        # gone. Python only warns, and CI does not fail on warnings.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            (dist / "SOURCE_COMMIT").write_text(f"{'b' * 40}\n", encoding="utf-8")

            with self.assertRaises(ValueError) as caught:
                engram_release.archive_compose(
                    "0.4.0", "macos", dist, root / "out", COMMIT
                )
            self.assertIn("SOURCE_COMMIT", str(caught.exception))

    def test_a_rejected_payload_leaves_no_archive_behind(self) -> None:
        # A member rejected mid-walk used to leave a valid, readable, truncated
        # zip on disk -- which would satisfy both `if-no-files-found: error` and
        # the publish job's "files on disk equal the declared set" check.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            (root / "secret.txt").write_text("SENSITIVE\n", encoding="utf-8")
            (dist / "Engram.app" / "zzz-late").symlink_to("../../secret.txt")

            out = root / "out"
            with self.assertRaises(ValueError):
                engram_release.archive_compose("0.4.0", "macos", dist, out, COMMIT)
            self.assertEqual(
                sorted(p.name for p in out.iterdir()) if out.exists() else [],
                [],
                "a partial archive survived a rejection",
            )

    def test_a_symlink_loop_fails_with_a_message_not_a_traceback(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            app = dist / "Engram.app"
            (app / "a").symlink_to("b")
            (app / "b").symlink_to("a")

            # The message is asserted, not just the type. `Path.resolve()`
            # raises RuntimeError for a loop on macOS and silently tolerates it
            # on Linux, so this test passed on a developer machine for the
            # wrong reason and failed in CI. Naming the message pins that the
            # explicit walk is what refuses it, on every platform.
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_compose(
                    "0.4.0", "macos", dist, root / "out", COMMIT
                )
            self.assertIn("symlink loop", str(caught.exception))

    def test_a_dangling_symlink_is_still_accepted(self) -> None:
        # The false-positive direction for the loop check: a jpackage bundle
        # legitimately contains links whose target is not present, and refusing
        # those would break the macOS build.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            (dist / "Engram.app" / "Fw").symlink_to("Versions/Current/Fw")

            output = engram_release.archive_compose(
                "0.4.0", "macos", dist, root / "out", COMMIT
            )
            with zipfile.ZipFile(output) as archive:
                member = "engram-compose-macos-v0.4.0/Engram.app/Fw"
                self.assertEqual(archive.read(member), b"Versions/Current/Fw")

    def test_a_symlink_cannot_satisfy_the_engine_check(self) -> None:
        # Otherwise a link named `libengram_capi.dylib` would pass the presence
        # and non-empty checks while shipping no engine at all.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            engine = next(dist.rglob(COMPOSE_ENGINE_FILENAMES["macos"]))
            other = engine.with_name("something.txt")
            other.write_text("not an engine\n", encoding="utf-8")
            engine.unlink()
            engine.symlink_to("something.txt")

            with self.assertRaises(ValueError) as caught:
                engram_release.archive_compose(
                    "0.4.0", "macos", dist, root / "out", COMMIT
                )
            self.assertIn(COMPOSE_STEM, str(caught.exception))

    def test_refuses_a_member_name_a_windows_extractor_would_split(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            (dist / "Engram.app" / "..\\..\\evil.exe").write_bytes(b"MZ")
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_compose(
                    "0.4.0", "macos", dist, root / "out", COMMIT
                )
            self.assertIn("unsafe archive member name", str(caught.exception))

    def test_refuses_a_name_windows_would_strip_to_another_member(self) -> None:
        # The bypass an allowlist makes unreachable rather than patching. Win32
        # strips a trailing dot from every path component, so `index.html.` and
        # `index.html` are two members here and ONE file on a Windows
        # downloader's machine -- the later one silently wins. No symlink and
        # no code execution needed: one file committed under a directory that
        # is copied into the payload verbatim.
        for name in ["config.json.", "config.json "]:
            with self.subTest(name=name):
                with tempfile.TemporaryDirectory() as tmp:
                    root = Path(tmp)
                    dist = _write_compose_dist(root)
                    app = dist / "Engram.app" / "Contents" / "app"
                    (app / "config.json").write_text("{}\n", encoding="utf-8")
                    (app / name).write_text("ATTACKER\n", encoding="utf-8")
                    with self.assertRaises(ValueError) as caught:
                        engram_release.archive_compose(
                            "0.4.0", "macos", dist, root / "out", COMMIT
                        )
                    self.assertIn("dot or space", str(caught.exception))

    def test_refuses_a_reserved_windows_device_name(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            (dist / "Engram.app" / "NUL.txt").write_text("x\n", encoding="utf-8")
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_compose(
                    "0.4.0", "macos", dist, root / "out", COMMIT
                )
            self.assertIn("reserved Windows device name", str(caught.exception))

    def test_refuses_a_name_outside_the_publishable_character_set(self) -> None:
        # A colon is an NTFS alternate-data-stream separator; the allowlist
        # rejects it without having had to know that.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            (dist / "Engram.app" / "a:b.txt").write_text("x\n", encoding="utf-8")
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_compose(
                    "0.4.0", "macos", dist, root / "out", COMMIT
                )
            self.assertIn("publishable character set", str(caught.exception))

    def test_the_real_payload_shapes_are_accepted(self) -> None:
        # The allowlist's cost is false positives, which fail the release. These
        # are the shapes the actual builds emit -- Vite hashes, a jpackage
        # bundle, a code-signature directory, spaced names -- measured against
        # the app tree rather than guessed.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            app = dist / "Engram.app" / "Contents"
            (app / "_CodeSignature").mkdir()
            (app / "_CodeSignature" / "CodeResources").write_text("<x/>", encoding="utf-8")
            (app / "Info.plist").write_text("<x/>", encoding="utf-8")
            (app / "app" / "index-D4f_9a2b.js").write_text("//", encoding="utf-8")
            (app / "app" / "NotoSansTamil-Static.ttf").write_bytes(b"\x00\x01\x00\x00")
            (app / "app" / "ASSEMBLY_EXCEPTION").write_text("x", encoding="utf-8")
            (app / "app" / "Java Runtime.cfg").write_text("x", encoding="utf-8")
            (app / "app" / ".jpackage.xml").write_text("<x/>", encoding="utf-8")

            output = engram_release.archive_compose(
                "0.4.0", "macos", dist, root / "out", COMMIT
            )
            self.assertTrue(output.is_file())

    def test_refuses_a_hard_link(self) -> None:
        # `_write_symlink` refuses to follow a symlink out of the payload; a
        # hard link is the same reach with none of the tells.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            secret = root / "secret.txt"
            secret.write_text("AWS_SECRET=hunter2\n", encoding="utf-8")
            try:
                os.link(secret, dist / "Engram.app" / "harmless.txt")
            except OSError:
                self.skipTest("filesystem does not support hard links")
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_compose(
                    "0.4.0", "macos", dist, root / "out", COMMIT
                )
            self.assertIn("hard link", str(caught.exception))

    def test_an_empty_directory_survives(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            (dist / "Engram.app" / "Contents" / "PlugIns").mkdir()
            output = engram_release.archive_compose(
                "0.4.0", "macos", dist, root / "out", COMMIT
            )
            with zipfile.ZipFile(output) as archive:
                self.assertIn(
                    "engram-compose-macos-v0.4.0/Engram.app/Contents/PlugIns/",
                    archive.namelist(),
                )

    def test_setuid_and_world_write_are_not_published(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            planted = dist / "Engram.app" / "planted.sh"
            planted.write_text("#!/bin/sh\n", encoding="utf-8")
            planted.chmod(0o6777)

            output = engram_release.archive_compose(
                "0.4.0", "macos", dist, root / "out", COMMIT
            )
            member = "engram-compose-macos-v0.4.0/Engram.app/planted.sh"
            with zipfile.ZipFile(output) as archive:
                mode = archive.getinfo(member).external_attr >> 16
            self.assertEqual(mode & 0o7000, 0, "setuid/setgid survived")
            self.assertEqual(mode & 0o022, 0, "group/other write survived")
            self.assertTrue(mode & 0o100, "the executable bit was lost")

    def test_refuses_a_distribution_that_was_never_built(self) -> None:
        # The failure this replaced was the opposite shape -- a packaging step
        # that could not find its tool. A missing distribution should say so
        # rather than produce an empty archive the publish job accepts.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_compose(
                    "0.4.0", "macos", root / "nope", root / "out", COMMIT
                )
            self.assertIn("does not exist", str(caught.exception))

    def test_refuses_an_unknown_platform_and_a_bad_commit(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            with self.assertRaises(ValueError):
                engram_release.archive_compose(
                    "0.4.0", "solaris", dist, root / "out", COMMIT
                )
            with self.assertRaises(ValueError):
                engram_release.archive_compose(
                    "0.4.0", "macos", dist, root / "out", "abc"
                )

    def test_every_platform_the_release_declares_can_be_archived(self) -> None:
        # Windows is the point of this test: `zip` does not exist in Git Bash
        # there, so the platform built and then failed to package. Nothing in
        # this path is platform-specific any more, and this pins that.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dist = _write_compose_dist(root)
            for platform in engram_release.COMPOSE_TARGETS:
                with self.subTest(platform=platform):
                    output = engram_release.archive_compose(
                        "0.4.0", platform, dist, root / platform, COMMIT
                    )
                    self.assertTrue(output.is_file())
                    self.assertIn(
                        output.name, engram_release.artifact_names("0.4.0")
                    )


def _mach_o(
    defined: list[str],
    undefined: list[str] = [],
    *,
    dylibs: list[str] | None = None,
    rpaths: list[str] | None = None,
    signed: bool = False,
) -> bytes:
    """A minimal 64-bit Mach-O carrying these symbols, dependencies, and signature.

    Synthesised rather than compiled, so the tests run on the Linux runner too
    -- there is no Mach-O toolchain there, and a fixture that could only be
    built on macOS would skip exactly where CI runs most. Built to the real
    layout, because the parser reads that layout.
    """

    names = [(name, N_SECT) for name in defined] + [
        (name, N_UNDF) for name in undefined
    ]

    strings = b"\x00"
    offsets = []
    for name, _ in names:
        offsets.append(len(strings))
        strings += f"_{name}".encode() + b"\x00"

    commands = b""
    for path in dylibs or []:
        raw = path.encode() + b"\x00"
        size = 24 + len(raw)
        size += (-size) % 8  # commands are 8-byte aligned
        body = struct.pack("<IIIIII", 0x0C, size, 24, 0, 0, 0) + raw
        commands += body.ljust(size, b"\x00")
    for path in rpaths or []:
        raw = path.encode() + b"\x00"
        size = 12 + len(raw)
        size += (-size) % 8
        body = struct.pack("<III", 0x1C | 0x80000000, size, 12) + raw
        commands += body.ljust(size, b"\x00")
    if signed:
        commands += struct.pack("<IIII", 0x1D, 16, 0, 0)

    symtab_size = 24
    symoff = 32 + len(commands) + symtab_size
    stroff = symoff + len(names) * 16
    commands += struct.pack(
        "<IIIIII", 0x2, symtab_size, symoff, len(names), stroff, len(strings)
    )
    ncmds = len(dylibs or []) + len(rpaths or []) + (1 if signed else 0) + 1

    header = struct.pack(
        "<IiiIIIII", 0xFEEDFACF, 0x0100000C, 0, 2, ncmds, len(commands), 0, 0
    )
    table = b"".join(
        struct.pack("<IBBHQ", offset, kind | 0x01, 1, 0, 0x1000)
        for offset, (_, kind) in zip(offsets, names)
    )
    return header + commands + table + strings


def _fat_mach_o(slices: list[bytes]) -> bytes:
    """A universal binary wrapping the given thin slices."""

    header = struct.pack(">II", 0xCAFEBABE, len(slices))
    offset = 8 + 20 * len(slices)
    offset += (-offset) % 4096
    body = b""
    for index, thin in enumerate(slices):
        start = offset + len(body)
        header += struct.pack(">iiIII", 0x0100000C, 0, start, len(thin), 12)
        body += thin
    return header.ljust(offset, b"\x00") + body


N_SECT = 0x0E
N_UNDF = 0x00

ENGINE_SYMBOLS = [
    "eg_engram_app_props",
    "eg_handle_engram_app_event",
    "eg_session_new_demo",
    "eg_snapshot",
    "eg_load_snapshot",
    "eg_export_anki_apkg",
    "eg_merge_anki_apkg",
    "eg_session_free",
    "eg_string_free",
]


# The standard Mosaic app ABI, which the BUNDLED runtime exports. SwiftUI used
# to link `engram-capi` statically and was checked for `eg_*` symbols in its
# executable; its host now reaches the engine through this runtime instead, so
# the fixtures below carry a resource bundle rather than a fat executable.
RUNTIME_SYMBOLS = [
    "mosaic_app_create",
    "mosaic_app_destroy",
    "mosaic_app_dispatch",
    "mosaic_app_snapshot",
    "mosaic_app_restore",
    # No `_app` infix, which is exactly why a filter on `mosaic_app_*` could not
    # see it -- and it is one the loader's RESOLVE macro hard-requires.
    "mosaic_buffer_free",
    "mosaic_app_complete_effect",
]


def _write_swiftui_bundle(
    root: Path,
    *,
    symbols: int = 9,
    undefined: int = 0,
    executable_name: str = "Engram",
    runtime_symbols: int = len(RUNTIME_SYMBOLS),
    runtime_at: str = "root",
) -> Path:
    """A stand-in for the `.app` the SwiftUI build produces.

    `runtime_at` places the resource bundle where the shipped app puts it
    ("root") or where an earlier version of the build script wrongly put it
    ("resources"), which is the layout that fatal-errors on launch anywhere but
    the build machine. "none" omits it entirely.
    """

    bundle = root / "swiftui" / "Engram.app"
    (bundle / "Contents" / "MacOS").mkdir(parents=True)
    (bundle / "Contents" / "Resources").mkdir(parents=True)

    if runtime_at != "none":
        parent = bundle if runtime_at == "root" else bundle / "Contents" / "Resources"
        runtime_dir = parent / "App_App.bundle" / "Runtime"
        runtime_dir.mkdir(parents=True)
        (runtime_dir / "libmosaic_app.dylib").write_bytes(
            _mach_o(RUNTIME_SYMBOLS[:runtime_symbols])
        )
    (bundle / "Contents" / "Info.plist").write_bytes(
        plistlib.dumps(
            {
                "CFBundleExecutable": executable_name,
                "CFBundleIdentifier": "dev.mosaic.engram",
                "CFBundlePackageType": "APPL",
            }
        )
    )
    (bundle / "Contents" / "PkgInfo").write_text("APPL????", encoding="utf-8")
    binary = bundle / "Contents" / "MacOS" / executable_name
    binary.write_bytes(
        _mach_o(ENGINE_SYMBOLS[:symbols], ENGINE_SYMBOLS[symbols : symbols + undefined])
    )
    binary.chmod(0o755)
    return bundle


class ArchiveSwiftUITests(unittest.TestCase):
    def test_archives_only_the_app_bundle(self) -> None:
        # The bug this caught in review: archiving the SwiftPM project directory
        # instead swept in `.build/` -- module caches, object files, the dSYM,
        # the static archive -- turning a 3.8 MB app into a 47 MB download. The
        # app ran perfectly either way, so only the member list showed it.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_swiftui_bundle(root)
            # Litter beside the bundle, exactly as a real build leaves it.
            (bundle.parent / ".build" / "release").mkdir(parents=True)
            (bundle.parent / ".build" / "release" / "App").write_bytes(b"\x00" * 4096)
            (bundle.parent / "Package.swift").write_text("// swift-tools-version:5.10\n")

            output = engram_release.archive_swiftui(
                "0.4.0", "macos", bundle, root / "out", COMMIT
            )
            self.assertEqual(output.name, "engram-swiftui-macos-v0.4.0.zip")
            with zipfile.ZipFile(output) as archive:
                names = archive.namelist()
            self.assertEqual(
                [n for n in names if ".build" in n or "Package.swift" in n],
                [],
                "build litter reached the payload",
            )
            self.assertIn(
                "engram-swiftui-macos-v0.4.0/Engram.app/Contents/MacOS/Engram", names
            )
            self.assertIn("engram-swiftui-macos-v0.4.0/SOURCE_COMMIT", names)

    def test_the_executable_stays_executable(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_swiftui_bundle(root)
            output = engram_release.archive_swiftui(
                "0.4.0", "macos", bundle, root / "out", COMMIT
            )
            member = "engram-swiftui-macos-v0.4.0/Engram.app/Contents/MacOS/Engram"
            with zipfile.ZipFile(output) as archive:
                mode = archive.getinfo(member).external_attr >> 16
            self.assertTrue(mode & 0o111, f"lost the executable bit: {mode:o}")

    def test_accepts_an_executable_with_no_engine_symbols(self) -> None:
        # The inverse of the check this replaced, and the reason it had to go.
        #
        # SwiftUI used to link `engram-capi` statically, so an executable with
        # zero `eg_*` symbols meant a broken build and was refused. Its host now
        # reaches the engine through the bundled standard runtime, so zero is
        # what a CORRECT executable has -- and the old assertion rejected every
        # good build. CI caught that; nothing here did, because every fixture
        # was written for the old architecture.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_swiftui_bundle(root, symbols=0)
            defined, _ = engram_release.linked_engine_symbols(
                (bundle / "Contents" / "MacOS" / "Engram").read_bytes()
            )
            self.assertEqual(
                defined, set(), "the fixture must have no eg_* symbols to prove anything"
            )
            archive = engram_release.archive_swiftui(
                "0.4.0", "macos", bundle, root / "out", COMMIT
            )
            self.assertTrue(archive.is_file())

    def test_refuses_a_runtime_missing_mosaic_buffer_free(self) -> None:
        # The symbol a `mosaic_app_*` filter cannot see.
        #
        # `CMosaicRuntime.c` resolves it through the branch that FAILS, so a
        # runtime without it is refused by `resolve_symbols`, `is_ready()`
        # returns false, and every deck operation reports UNAVAILABLE. It has no
        # `_app` infix, so the first version of this gate counted six
        # `mosaic_app_*` symbols, found six, and shipped a dead app.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_swiftui_bundle(root)
            runtime = bundle / "App_App.bundle" / "Runtime" / "libmosaic_app.dylib"
            without = [s for s in RUNTIME_SYMBOLS if s != "mosaic_buffer_free"]
            self.assertEqual(
                len(without), 6, "the fixture must still carry six mosaic_app_* symbols"
            )
            runtime.write_bytes(_mach_o(without))
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_swiftui(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            self.assertIn("mosaic_buffer_free", str(caught.exception))

    def test_a_universal_runtime_is_scanned_for_the_right_symbols(self) -> None:
        # The fat-binary path used to recurse into each slice WITHOUT the
        # prefix, so it scanned a universal runtime for `eg_*` and found none.
        # That failed both ways: a correct universal build was rejected, and one
        # carrying only `eg_*` symbols was published.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_swiftui_bundle(root)
            runtime = bundle / "App_App.bundle" / "Runtime" / "libmosaic_app.dylib"
            slice_bytes = _mach_o(RUNTIME_SYMBOLS)
            runtime.write_bytes(_fat_mach_o([slice_bytes, slice_bytes]))
            archive = engram_release.archive_swiftui(
                "0.4.0", "macos", bundle, root / "out", COMMIT
            )
            self.assertTrue(archive.is_file())

    def test_refuses_an_incomplete_runtime(self) -> None:
        # The bundled runtime is there but does not export the whole app ABI --
        # the shape a half-built or stale library would take. Five of six is
        # the interesting case: the missing one could be
        # `mosaic_app_complete_effect`, which every `[host_effects]` handler
        # answers through, and a floor of five would have accepted it.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_swiftui_bundle(root, runtime_symbols=5)
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_swiftui(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            # Named, not counted: the error says WHICH are missing.
            self.assertIn("does not define", str(caught.exception))
            self.assertIn("mosaic_buffer_free", str(caught.exception))

    def test_refuses_a_bundle_with_no_info_plist(self) -> None:
        # Without it macOS does not treat the directory as an application: it
        # opens as a folder rather than launching.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_swiftui_bundle(root)
            (bundle / "Contents" / "Info.plist").unlink()
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_swiftui(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            self.assertIn("Info.plist", str(caught.exception))

    def test_refuses_a_bundle_with_no_executable(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_swiftui_bundle(root)
            (bundle / "Contents" / "MacOS" / "Engram").unlink()
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_swiftui(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            self.assertIn("must hold exactly", str(caught.exception))

    def test_refuses_something_that_is_not_a_bundle(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            plain = root / "notanapp"
            plain.mkdir()
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_swiftui(
                    "0.4.0", "macos", plain, root / "out", COMMIT
                )
            self.assertIn(".app", str(caught.exception))

    def test_refuses_a_runtime_that_only_references_the_symbols(self) -> None:
        # The case a byte scan cannot see, and the reason this reads the symbol
        # TABLE. Mach-O stores defined and undefined names identically in the
        # string table, so searching the file for `mosaic_app_...` gives the
        # same answer for a library that CONTAINS the engine and one that merely
        # expects it from somewhere else.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_swiftui_bundle(root, runtime_symbols=0)
            runtime = (
                bundle / "App_App.bundle" / "Runtime" / "libmosaic_app.dylib"
            )
            runtime.write_bytes(_mach_o([], RUNTIME_SYMBOLS))
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_swiftui(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            self.assertIn("does not define", str(caught.exception))
            self.assertIn("defined: none", str(caught.exception))

    def test_refuses_a_bundle_with_no_runtime_at_all(self) -> None:
        # The failure the whole check exists for: an `.app` that builds,
        # launches, and has no engine. Before the migration this could not
        # happen for SwiftUI, because the engine was linked INTO the executable
        # being copied; now it is a resource that the bundling step can simply
        # fail to bring along, which is exactly what the first version did.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_swiftui_bundle(root, runtime_at="none")
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_swiftui(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            self.assertIn("App_App.bundle/Runtime/libmosaic_app.dylib", str(caught.exception))

    def test_refuses_a_runtime_under_contents_resources(self) -> None:
        # The layout the build script produced first, and the one that matters
        # most to reject: SwiftPM's generated accessor resolves
        # `Bundle.main.bundleURL/App_App.bundle` -- the `.app` ROOT -- and never
        # looks in `Contents/Resources`. An app built this way runs on the
        # machine that built it, because the accessor's baked-in absolute
        # `.build` path still resolves there, and fatal-errors on every other
        # machine with `could not load resource bundle`.
        #
        # So this is a placement the check must refuse even though the runtime
        # is present, complete, and sitting somewhere entirely plausible.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_swiftui_bundle(root, runtime_at="resources")
            self.assertTrue(
                (
                    bundle
                    / "Contents"
                    / "Resources"
                    / "App_App.bundle"
                    / "Runtime"
                    / "libmosaic_app.dylib"
                ).is_file(),
                "the fixture must actually place a complete runtime, or this "
                "test passes for the wrong reason",
            )
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_swiftui(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            self.assertIn("Bundle.module looks", str(caught.exception))

    def test_scans_the_executable_the_plist_names(self) -> None:
        # A sorted glob takes whichever file sorts first, so a second file in
        # `Contents/MacOS` would be verified while the executable macOS actually
        # launches ships unexamined -- and both get published.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_swiftui_bundle(root, symbols=0)  # the REAL one: empty
            decoy = bundle / "Contents" / "MacOS" / "Assets"  # sorts before Engram
            decoy.write_bytes(_mach_o(ENGINE_SYMBOLS))
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_swiftui(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            self.assertIn("must hold exactly", str(caught.exception))

    def test_refuses_a_symlink_that_escapes_the_bundle(self) -> None:
        # Staging puts the payload root ABOVE the bundle, so `_zip_tree`'s own
        # containment check would allow a link that leaves the `.app` and lands
        # beside it. Combined with a redirected `Contents/MacOS`, the verified
        # binary would not be in the archive at all.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_swiftui_bundle(root)
            (root / "outside").mkdir()
            (root / "outside" / "planted").write_text("x\n", encoding="utf-8")
            (bundle / "Contents" / "Resources" / "link").symlink_to("../../../outside")

            with self.assertRaises(ValueError) as caught:
                engram_release.archive_swiftui(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            self.assertIn("escapes the bundle", str(caught.exception))

    def test_a_link_inside_the_bundle_is_kept(self) -> None:
        # The false-positive direction: a `.app` may legitimately link within
        # itself, and refusing that would break a valid build.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_swiftui_bundle(root)
            (bundle / "Contents" / "Resources" / "alias").symlink_to("../PkgInfo")

            output = engram_release.archive_swiftui(
                "0.4.0", "macos", bundle, root / "out", COMMIT
            )
            member = (
                "engram-swiftui-macos-v0.4.0/Engram.app/Contents/Resources/alias"
            )
            with zipfile.ZipFile(output) as archive:
                self.assertEqual(archive.read(member), b"../PkgInfo")

    def test_refuses_a_symlinked_macos_directory(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_swiftui_bundle(root)
            macos = bundle / "Contents" / "MacOS"
            elsewhere = root / "elsewhere"
            elsewhere.mkdir()
            (elsewhere / "Engram").write_bytes(_mach_o(ENGINE_SYMBOLS))
            shutil.rmtree(macos)
            macos.symlink_to(elsewhere)

            with self.assertRaises(ValueError) as caught:
                engram_release.archive_swiftui(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            self.assertIn("not a real directory", str(caught.exception))

    def test_swiftui_name_is_in_the_declared_set(self) -> None:
        declared = set(engram_release.artifact_names("0.4.0"))
        for platform in engram_release.SWIFTUI_TARGETS:
            self.assertIn(
                engram_release.swiftui_artifact_name("0.4.0", platform), declared
            )

    def test_swiftui_is_macos_only(self) -> None:
        # Not an oversight to be corrected later: it is a SwiftUI app, so there
        # is nowhere else for it to run.
        self.assertEqual(sorted(engram_release.SWIFTUI_TARGETS), ["macos"])
        with self.assertRaises(ValueError):
            engram_release.swiftui_artifact_name("0.4.0", "linux")


ENGINE_FILENAMES = {
    "linux": "libengram_capi.so",
    "macos": "libengram_capi.dylib",
    "windows": "engram_capi.dll",
}

# What a MIGRATED backend's bundle carries, derived rather than written down.
#
# These fixtures used to hardcode `engram_capi` for Flutter, which was correct
# until Flutter migrated and then refused every good bundle. Deriving it from
# the manifest means the layout and contents tests below keep testing layout and
# contents across a migration instead of turning into tripwires for the PR that
# performs one -- which is the same argument `_engine_stem_for` makes in the
# code it tests.
#
# Which engine is the right one is pinned separately, by
# `test_the_expected_engine_is_read_from_the_manifest`; nothing here is trying
# to make that claim.
def _engine_filename(platform: str, stem: str) -> str:
    prefix = "" if platform == "windows" else "lib"
    suffix = {"linux": ".so", "macos": ".dylib", "windows": ".dll"}[platform]
    return f"{prefix}{stem}{suffix}"


FLUTTER_STEM = engram_release._engine_stem_for("flutter")
FLUTTER_ENGINE_FILENAMES = {
    platform: _engine_filename(platform, FLUTTER_STEM)
    for platform in ("linux", "macos", "windows")
}


def _write_flutter_bundle(
    root: Path, platform: str, *, engine_dir: str | None = None, empty: bool = False
) -> Path:
    """A stand-in for what `flutter build <platform>` leaves behind.

    `engine_dir` overrides where the library is placed, which is how the
    wrong-layout cases are built -- the whole point being that each platform's
    loader reads a different directory.
    """

    names = {"linux": "bundle", "macos": "engram.app", "windows": "Release"}
    bundle = root / platform / names[platform]
    bundle.mkdir(parents=True)

    if platform == "macos":
        (bundle / "Contents" / "MacOS").mkdir(parents=True)
        (bundle / "Contents" / "MacOS" / "engram").write_bytes(b"\xcf\xfa\xed\xfe")
    else:
        (bundle / "engram").write_bytes(b"\x7fELF")

    where = engine_dir if engine_dir is not None else (
        engram_release.FLUTTER_ENGINE_DIRS[platform]
    )
    target = bundle / where if where else bundle
    target.mkdir(parents=True, exist_ok=True)
    # Real container magic, because the check reads it: ELF, Mach-O, and PE.
    # A fixture with made-up bytes would exercise the filename match and skip
    # the part that distinguishes a library from a `.pdb`.
    #
    # macOS is UNIVERSAL here, because a universal runtime is what the release
    # actually produces: `flutter build macos --release` has no
    # `--target-platform`, so it builds arm64 and x86_64 and `lipo`s them.
    # A thin fixture is not a weaker stand-in for that, it is a DIFFERENT
    # artifact -- and `_reject_thin_macos_flutter_engine` is entitled to refuse
    # it. That check is gated on the engine STEM, so it lay dormant over these
    # bundles until the `[host_effects]` migration renamed the stem to
    # `mosaic_app`; the day it woke up it failed them on the fixture's own
    # hand-written bytes, which say nothing about what a real build emits.
    rest = b"\x00rest-of-the-library\x00"
    thin_macho = b"\xcf\xfa\xed\xfe" + rest
    payload = {
        "linux": b"\x7fELF" + rest,
        "macos": _fat_mach_o([thin_macho, thin_macho]),
        "windows": b"MZ" + rest,
    }
    (target / FLUTTER_ENGINE_FILENAMES[platform]).write_bytes(
        b"" if empty else payload[platform]
    )
    return bundle


class UniversalMacosRuntimeTests(unittest.TestCase):
    """A macOS Flutter artifact must ship a universal runtime.

    Tested against the helper directly rather than only through
    `archive_flutter`, because the check is gated on the MIGRATED engine stem
    and Flutter still binds `engram-capi` on this branch — so every archive
    test passes with the check dormant, which proves nothing about it.

    That gap is the whole reason these exist: the universality was previously
    established by running `lipo -archs` once by hand and writing the result in
    a changelog, and `LIBRARY_MAGIC["macos"]` accepts the fat magic without
    requiring it.
    """

    @staticmethod
    def _macho(magic: bytes, architectures: int) -> bytes:
        """A Mach-O header: 4-byte magic, then big-endian `nfat_arch`."""
        return magic + architectures.to_bytes(4, "big") + b"\x00" * 24

    def _engine(self, payload: bytes) -> Path:
        directory = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, directory, True)
        path = directory / "libmosaic_app.dylib"
        path.write_bytes(payload)
        return path

    def test_a_universal_runtime_is_accepted(self) -> None:
        for magic in (b"\xca\xfe\xba\xbe", b"\xca\xfe\xba\xbf"):
            with self.subTest(magic=magic):
                engine = self._engine(self._macho(magic, 2))
                engram_release._reject_thin_macos_flutter_engine(
                    "macos", "mosaic_app", engine
                )

    def test_a_thin_runtime_is_refused(self) -> None:
        # `\xcf\xfa\xed\xfe` is a 64-bit little-endian Mach-O: a perfectly
        # valid dylib, and exactly what a plain `cargo build` produces.
        engine = self._engine(self._macho(b"\xcf\xfa\xed\xfe", 0))
        with self.assertRaises(ValueError) as caught:
            engram_release._reject_thin_macos_flutter_engine(
                "macos", "mosaic_app", engine
            )
        self.assertIn("not universal", str(caught.exception))

    def test_a_fat_container_holding_one_architecture_is_refused(self) -> None:
        # Legal, and exactly the artifact a magic-only check would wave
        # through while it serves half the Macs it is offered to.
        engine = self._engine(self._macho(b"\xca\xfe\xba\xbe", 1))
        with self.assertRaises(ValueError) as caught:
            engram_release._reject_thin_macos_flutter_engine(
                "macos", "mosaic_app", engine
            )
        self.assertIn("1 architecture", str(caught.exception))

    def test_it_does_not_fire_where_it_does_not_apply(self) -> None:
        """Three exemptions, each for its own reason.

        Without these the check would refuse artifacts that are correct: a
        Linux `.so` has no fat format, and a backend still binding
        `engram-capi` is built host-only by a path this says nothing about.
        """

        thin = self._engine(self._macho(b"\xcf\xfa\xed\xfe", 0))
        for platform, stem in [
            ("linux", "mosaic_app"),
            ("windows", "mosaic_app"),
            ("macos", "engram_capi"),
        ]:
            with self.subTest(platform=platform, stem=stem):
                engram_release._reject_thin_macos_flutter_engine(
                    platform, stem, thin
                )

    def test_a_truncated_file_is_refused_rather_than_read_past(self) -> None:
        engine = self._engine(b"\xca\xfe\xba\xbe")
        with self.assertRaises(ValueError):
            engram_release._reject_thin_macos_flutter_engine(
                "macos", "mosaic_app", engine
            )


class ArchiveFlutterTests(unittest.TestCase):
    def test_archives_each_platform(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for platform in engram_release.FLUTTER_TARGETS:
                with self.subTest(platform=platform):
                    bundle = _write_flutter_bundle(root, platform)
                    output = engram_release.archive_flutter(
                        "0.4.0", platform, bundle, root / f"out-{platform}", COMMIT
                    )
                    self.assertEqual(
                        output.name, f"engram-flutter-{platform}-v0.4.0.zip"
                    )
                    self.assertIn(
                        output.name, engram_release.artifact_names("0.4.0")
                    )

    def test_refuses_a_bundle_with_no_engine(self) -> None:
        # `flutter build` succeeds whether or not the engine was copied in, so
        # this is a runtime failure behind a green build: the app launches and
        # every deck operation silently does nothing.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_flutter_bundle(root, "macos")
            next(bundle.rglob(FLUTTER_ENGINE_FILENAMES["macos"])).unlink()
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_flutter(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            self.assertIn(f"no {FLUTTER_STEM} engine", str(caught.exception))

    def test_refuses_an_engine_in_the_wrong_place_for_this_platform(self) -> None:
        # The trap this backend actually has. Flutter puts native libraries in
        # `Contents/Frameworks` on macOS, `lib` on Linux, and beside the
        # executable on Windows. An engine present but in another platform's
        # location passes any "is it in the bundle" check and produces an app
        # whose loader cannot find it -- which is exactly how the Compose
        # backend shipped a distribution with no usable engine.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_flutter_bundle(root, "macos", engine_dir="lib")
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_flutter(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            message = str(caught.exception)
            self.assertIn("not where macos looks for it", message)
            self.assertIn("Contents/Frameworks", message)

    def test_macos_accepts_the_framework_the_native_assets_hook_installs(
        self,
    ) -> None:
        """A migrated Flutter does not ship a bare `.dylib` on macOS.

        Flutter's native-assets hook installs the standard runtime as a
        FRAMEWORK — `Contents/Frameworks/mosaic_app.framework/Versions/A/
        mosaic_app`, a Mach-O with no `lib` prefix, no extension, and one
        directory deeper than a plain library. Measured on a real
        `flutter build macos`, not invented for this test.

        Every other fixture here writes a bare library, so nothing covered the
        shape this backend actually produces, and `_find_engine` returned
        `None` for a perfectly good bundle — the mirror of the `archive_qt`
        bug, which accepted a bad one.
        """

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_flutter_bundle(root, "macos")
            frameworks = bundle / "Contents" / "Frameworks"
            bare = frameworks / FLUTTER_ENGINE_FILENAMES["macos"]
            payload = bare.read_bytes()
            bare.unlink()

            versions = frameworks / f"{FLUTTER_STEM}.framework" / "Versions" / "A"
            versions.mkdir(parents=True)
            (versions / FLUTTER_STEM).write_bytes(payload)
            # The symlink Flutter leaves at the framework root. It must not be
            # what the check returns — `_find_engine` skips symlinks — so its
            # presence is part of the fixture rather than incidental.
            (frameworks / f"{FLUTTER_STEM}.framework" / FLUTTER_STEM).symlink_to(
                Path("Versions") / "A" / FLUTTER_STEM
            )

            output = engram_release.archive_flutter(
                "0.4.0", "macos", bundle, root / "out", COMMIT
            )
            self.assertEqual(output.name, "engram-flutter-macos-v0.4.0.zip")

    def test_a_thin_macos_engine_is_refused_through_the_archiver(self) -> None:
        """The universality check, pinned where the release actually calls it.

        `_reject_thin_macos_flutter_engine` had thorough tests that invoked it
        DIRECTLY, and it still sat dormant over every bundle this class builds
        for two commits, because the call site is gated on the engine stem and
        nothing exercised it through `archive_flutter`. Tests against a helper
        cannot tell you the helper is reached: the same suite passes whether
        the call site is there, mis-gated, or deleted outright.

        So this one goes through the archiver, on a bundle shaped exactly like
        the one the accepting test uses -- the ONLY difference is the engine's
        container -- and the release step runs this same entry point.
        """

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_flutter_bundle(root, "macos")
            engine = next(bundle.rglob(FLUTTER_ENGINE_FILENAMES["macos"]))
            engine.write_bytes(b"\xcf\xfa\xed\xfe" + b"\x00thin\x00")
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_flutter(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            self.assertIn("not universal", str(caught.exception))

    def test_a_framework_outside_the_loader_directory_is_still_refused(self) -> None:
        """Recursion is scoped to the engine directory, not the whole bundle.

        Finding the framework needs a recursive search, and a recursive search
        is exactly how a layout check stops checking layout. So: same framework,
        one directory too high, and it must still fail.
        """

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_flutter_bundle(root, "macos")
            contents = bundle / "Contents"
            bare = contents / "Frameworks" / FLUTTER_ENGINE_FILENAMES["macos"]
            payload = bare.read_bytes()
            bare.unlink()

            # In `Contents/`, beside `Frameworks/` rather than inside it.
            versions = contents / f"{FLUTTER_STEM}.framework" / "Versions" / "A"
            versions.mkdir(parents=True)
            (versions / FLUTTER_STEM).write_bytes(payload)

            with self.assertRaises(ValueError) as caught:
                engram_release.archive_flutter(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            self.assertIn("not where macos looks for it", str(caught.exception))

    def test_each_platform_rejects_the_others_layout(self) -> None:
        # So the layout table cannot be quietly collapsed to one directory.
        others = {
            "linux": "Contents/Frameworks",
            "macos": "lib",
            "windows": "lib",
        }
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for platform, wrong in others.items():
                with self.subTest(platform=platform):
                    bundle = _write_flutter_bundle(
                        root / platform, platform, engine_dir=wrong
                    )
                    with self.assertRaises(ValueError) as caught:
                        engram_release.archive_flutter(
                            "0.4.0", platform, bundle, root / "o", COMMIT
                        )
                    self.assertIn("not where", str(caught.exception))

    def test_windows_wants_the_engine_beside_the_executable(self) -> None:
        # The one platform whose directory is the bundle root, so an empty
        # string in the layout table is meaningful rather than a placeholder.
        self.assertEqual(engram_release.FLUTTER_ENGINE_DIRS["windows"], "")
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_flutter_bundle(root, "windows")
            self.assertTrue((bundle / FLUTTER_ENGINE_FILENAMES["windows"]).is_file())
            engram_release.archive_flutter(
                "0.4.0", "windows", bundle, root / "out", COMMIT
            )

    def test_refuses_an_empty_engine(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            # An empty file cannot carry container magic, so it is refused as
            # "not a library" rather than "empty" -- the stricter check
            # subsumes the size test rather than reaching it.
            bundle = _write_flutter_bundle(root, "linux", empty=True)
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_flutter(
                    "0.4.0", "linux", bundle, root / "out", COMMIT
                )
            self.assertIn(f"no {FLUTTER_STEM} engine", str(caught.exception))

    def test_a_symlinked_engine_does_not_satisfy_the_check(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_flutter_bundle(root, "linux")
            engine = bundle / "lib" / FLUTTER_ENGINE_FILENAMES["linux"]
            real = bundle / "lib" / "other.bin"
            real.write_bytes(b"\x00")
            engine.unlink()
            engine.symlink_to("other.bin")
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_flutter(
                    "0.4.0", "linux", bundle, root / "out", COMMIT
                )
            self.assertIn(FLUTTER_STEM, str(caught.exception))

    def test_refuses_debug_symbols_named_like_the_engine(self) -> None:
        # A Rust cdylib on Windows emits `engram_capi.dll`,
        # `engram_capi.dll.lib` and `engram_capi.pdb` side by side, so a copy
        # step with a sloppy glob can pick up the debug symbols alone. A check
        # that matched on filename accepted exactly that.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_flutter_bundle(root, "windows")
            (bundle / FLUTTER_ENGINE_FILENAMES["windows"]).unlink()
            (bundle / f"{FLUTTER_STEM}.pdb").write_bytes(b"Microsoft C/C++ MSF 7.00")
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_flutter(
                    "0.4.0", "windows", bundle, root / "out", COMMIT
                )
            self.assertIn(f"no {FLUTTER_STEM} engine", str(caught.exception))

    def test_refuses_a_file_with_the_right_name_and_wrong_contents(self) -> None:
        for content, label in [(b"x", "one byte"), (b"not a library\n", "text")]:
            with self.subTest(label=label):
                with tempfile.TemporaryDirectory() as tmp:
                    root = Path(tmp)
                    bundle = _write_flutter_bundle(root, "linux")
                    (bundle / "lib" / FLUTTER_ENGINE_FILENAMES["linux"]).write_bytes(content)
                    with self.assertRaises(ValueError) as caught:
                        engram_release.archive_flutter(
                            "0.4.0", "linux", bundle, root / "out", COMMIT
                        )
                    self.assertIn(f"no {FLUTTER_STEM} engine", str(caught.exception))

    def test_accepts_a_versioned_soname(self) -> None:
        # `Path.stem` strips one suffix, so a real versioned soname
        # (`libengram_capi.so.0.4.0`) failed a stem-based match while
        # `engram_capi.pdb` passed it. Both directions were wrong.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_flutter_bundle(root, "linux")
            engine = bundle / "lib" / FLUTTER_ENGINE_FILENAMES["linux"]
            engine.rename(engine.with_name(f'{FLUTTER_ENGINE_FILENAMES["linux"]}.0.4.0'))
            engram_release.archive_flutter(
                "0.4.0", "linux", bundle, root / "out", COMMIT
            )

    def test_refuses_a_hard_link_that_staging_would_launder(self) -> None:
        # `_zip_tree` refuses hard links -- they reach outside the payload with
        # none of a symlink's tells -- but `shutil.copytree` DEREFERENCES one,
        # writing a fresh file with nlink 1, so that guard can never fire on a
        # staged tree. Verified before the fix: the outside file's bytes came
        # back out of the published archive verbatim.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_flutter_bundle(root, "linux")
            secret = root / "outside-secret.txt"
            secret.write_text("AUTHORIZATION: basic TOKEN\n", encoding="utf-8")
            try:
                os.link(secret, bundle / "lib" / "innocuous.dat")
            except OSError:
                self.skipTest("filesystem does not support hard links")

            with self.assertRaises(ValueError) as caught:
                engram_release.archive_flutter(
                    "0.4.0", "linux", bundle, root / "out", COMMIT
                )
            self.assertIn("hard link", str(caught.exception))

    def test_swiftui_also_refuses_a_hard_link(self) -> None:
        # Same laundering, same fix: the SwiftUI archiver stages the same way.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_swiftui_bundle(root)
            secret = root / "outside-secret.txt"
            secret.write_text("AUTHORIZATION: basic TOKEN\n", encoding="utf-8")
            try:
                os.link(secret, bundle / "Contents" / "Resources" / "innocuous.dat")
            except OSError:
                self.skipTest("filesystem does not support hard links")

            with self.assertRaises(ValueError) as caught:
                engram_release.archive_swiftui(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            self.assertIn("hard link", str(caught.exception))

    def test_flutter_ships_every_desktop_platform(self) -> None:
        self.assertEqual(
            sorted(engram_release.FLUTTER_TARGETS), ["linux", "macos", "windows"]
        )
        self.assertEqual(
            sorted(engram_release.FLUTTER_ENGINE_DIRS),
            sorted(engram_release.FLUTTER_TARGETS),
            "every target needs a declared engine directory",
        )

    def test_rejects_an_unknown_platform(self) -> None:
        with self.assertRaises(ValueError):
            engram_release.flutter_artifact_name("0.4.0", "solaris")


def _write_qt_bundle(
    root: Path, *, engine: bool = True, relocatable: bool = True, signed: bool = True
) -> Path:
    """A stand-in for the Qt `.app` after macdeployqt."""

    bundle = root / "qt" / "Engram.app"
    (bundle / "Contents" / "MacOS").mkdir(parents=True)
    (bundle / "Contents" / "Frameworks").mkdir(parents=True)
    (bundle / "Contents" / "Info.plist").write_bytes(
        plistlib.dumps({"CFBundleExecutable": "Engram", "CFBundlePackageType": "APPL"})
    )
    deps = ["@executable_path/../Frameworks/QtCore.framework/Versions/A/QtCore"]
    if not relocatable:
        deps.append("/opt/homebrew/opt/qtbase/lib/QtGui.framework/Versions/A/QtGui")
    (bundle / "Contents" / "MacOS" / "Engram").write_bytes(
        _mach_o(["main"], dylibs=deps, signed=signed)
    )
    if engine:
        # `libmosaic_app`, not `libengram_capi`. Qt migrated off the bespoke ABI
        # in #13728: the generated `MosaicHost.cpp` opens `libmosaic_app` and
        # resolves `mosaic_app_create`. This fixture wrote the retired engine,
        # so every Qt test here pinned a bundle shape the app cannot use.
        (bundle / "Contents" / "MacOS" / "libmosaic_app.dylib").write_bytes(
            _mach_o(["mosaic_app_create"], signed=True)
        )
    return bundle


class ArchiveQtTests(unittest.TestCase):
    def test_archives_a_deployed_bundle(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_qt_bundle(root)
            output = engram_release.archive_qt(
                "0.4.0", "macos", bundle, root / "out", COMMIT
            )
            self.assertEqual(output.name, "engram-qt-macos-v0.4.0.zip")
            self.assertIn(output.name, engram_release.artifact_names("0.4.0"))

    def test_the_expected_engine_is_read_from_the_manifest(self) -> None:
        """Which engine a backend ships is a fact about the manifest.

        A backend has migrated to the standard runtime exactly when Engram
        stops overriding its generated host, so `[host_assets]` is the source
        of truth and `_engine_stem_for` reads it rather than hardcoding.

        Only the STABLE ends are pinned, and which backends those are moves as
        the migrations land. Qt migrated in #13728 and cannot un-migrate;
        Flutter has now migrated too, in the change that edited this line — the
        previous version pinned it to `engram_capi` on the stated grounds that
        it "is not migrating in any open change", which was true when written
        and is the reason this assertion had to be revisited rather than merely
        satisfied. XAML is the stable unmigrated end and still overrides its
        generated host.

        **Compose is deliberately not pinned** — it is mid-migration, and
        asserting its current answer here would turn this test into a tripwire
        that fails the very PR that completes the migration, which is the
        opposite of useful.
        """

        self.assertEqual(engram_release._engine_stem_for("qt"), "mosaic_app")
        self.assertEqual(engram_release._engine_stem_for("flutter"), "mosaic_app")
        self.assertEqual(engram_release._engine_stem_for("xaml"), "engram_capi")

    def test_refuses_a_bundle_carrying_the_retired_engine(self) -> None:
        """The engine has to be the one the app opens, not merely *an* engine.

        Qt migrated off `engram-capi` in #13728, so the generated `MosaicHost`
        opens `libmosaic_app`. This check looked for `engram_capi`, which meant
        a bundle carrying only the retired library passed — and that is not a
        hypothetical shape: `build-native.sh` produced exactly it, placing
        `libengram_capi.dylib` in `Contents/MacOS` and no `libmosaic_app` at
        all. Both halves are fixed; this pins the verification half.
        """

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_qt_bundle(root)
            macos = bundle / "Contents" / "MacOS"
            (macos / "libmosaic_app.dylib").rename(macos / "libengram_capi.dylib")
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_qt(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            self.assertIn("mosaic_app", str(caught.exception))

    def test_refuses_a_bundle_that_links_qt_by_absolute_path(self) -> None:
        # THE check for a Qt payload. `qt_add_executable` links the frameworks
        # at absolute paths, so an undeployed binary runs perfectly for whoever
        # built it and fails to launch for everyone else -- and nothing about
        # the build says so. Measured against the real binary before
        # macdeployqt ran: 17 dependencies, 8 of them absolute Homebrew paths.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_qt_bundle(root, relocatable=False)
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_qt(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            message = str(caught.exception)
            self.assertIn("would not launch on a machine without them", message)
            self.assertIn("/opt/homebrew", message)

    def test_refuses_an_unsigned_bundle(self) -> None:
        # Separate from relocatability, because a bundle can pass that check
        # completely and still not start: macdeployqt INVALIDATES signatures
        # when it rewrites install names, and on arm64 the loader refuses such
        # a binary. Found the hard way -- the dependency check reported zero
        # absolute paths on a bundle that exited instantly with no output.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_qt_bundle(root, signed=False)
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_qt(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            self.assertIn("no code signature", str(caught.exception))

    def test_refuses_a_bundle_without_the_engine(self) -> None:
        # Qt does `QDir(appDir).filePath(...)`, and for a bundled app `appDir`
        # is Contents/MacOS -- so the engine belongs beside the executable, not
        # in Frameworks.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_qt_bundle(root, engine=False)
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_qt(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            # Names WHICH engine, because "an engine" was the bug: the
            # check used to accept the retired `engram_capi`.
            self.assertIn(
                "no mosaic_app engine beside its executable", str(caught.exception)
            )

    def test_an_engine_in_frameworks_does_not_count(self) -> None:
        # The engine planted here must be the one the app actually opens.
        #
        # This wrote `libengram_capi.dylib` and kept passing after the check
        # moved to `mosaic_app` -- but then it passed because the NAME was
        # wrong, not because the LOCATION was, which is the property it is
        # named for. Security review falsified it: deleting the
        # `Contents/MacOS` scoping entirely left the test green.
        #
        # The suite-count check that caught the other regression in this commit
        # cannot catch this one. A count notices a test that stopped running,
        # not one that kept running while asserting something else.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = _write_qt_bundle(root, engine=False)
            (bundle / "Contents" / "Frameworks" / "libmosaic_app.dylib").write_bytes(
                _mach_o(["mosaic_app_create"], signed=True)
            )
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_qt(
                    "0.4.0", "macos", bundle, root / "out", COMMIT
                )
            # Names WHICH engine, because "an engine" was the bug: the
            # check used to accept the retired `engram_capi`.
            self.assertIn(
                "no mosaic_app engine beside its executable", str(caught.exception)
            )

    def test_qt_declares_only_what_is_verified(self) -> None:
        # macOS only for now: `macdeployqt` and `windeployqt` ship with Qt and
        # Linux has no official equivalent, so each platform is its own piece of
        # work. Declaring more than is built would fail the publish job's
        # set-equality check at the very end of a release.
        self.assertEqual(sorted(engram_release.QT_TARGETS), ["macos"])
        with self.assertRaises(ValueError):
            engram_release.qt_artifact_name("0.4.0", "linux")


class MachOReaderTests(unittest.TestCase):
    def test_reports_absolute_dependencies_and_ignores_system_ones(self) -> None:
        binary = _mach_o(
            ["main"],
            dylibs=[
                "/usr/lib/libSystem.B.dylib",
                "/System/Library/Frameworks/AppKit.framework/AppKit",
                "@executable_path/../Frameworks/QtCore.framework/QtCore",
                "@rpath/libthing.dylib",
                "/opt/homebrew/opt/qtbase/lib/QtGui.framework/QtGui",
            ],
            rpaths=["@loader_path/../Frameworks"],
        )
        self.assertEqual(
            engram_release.non_relocatable_dependencies(binary, depth_in_bundle=2),
            ["/opt/homebrew/opt/qtbase/lib/QtGui.framework/QtGui"],
        )

    def test_parent_hops_are_bounded_by_depth_not_forbidden(self) -> None:
        # `@executable_path/../Frameworks/...` is the STANDARD macdeployqt
        # install name: from `Contents/MacOS` it climbs one level and lands
        # inside the bundle. Treating any `..` as an escape rejected every
        # correctly deployed Qt app -- caught only by running the check against
        # a real bundle rather than against fixtures I had written myself.
        legitimate = _mach_o(
            ["m"],
            dylibs=["@executable_path/../Frameworks/QtCore.framework/QtCore"],
            signed=True,
        )
        self.assertEqual(
            engram_release.non_relocatable_dependencies(legitimate, depth_in_bundle=2),
            [],
        )
        escaping = _mach_o(
            ["m"], dylibs=["@executable_path/../../../outside.dylib"], signed=True
        )
        self.assertEqual(
            len(engram_release.non_relocatable_dependencies(escaping, depth_in_bundle=2)),
            1,
        )

    def test_a_stray_rpath_is_tolerated_when_nothing_resolves_through_it(self) -> None:
        # Measured on the real bundle: 4 binaries carry an outside LC_RPATH and
        # none of them has an `@rpath` dependency, so dyld never consults it.
        # Refusing there would have failed every Qt release over a path that
        # does nothing.
        binary = _mach_o(
            ["m"],
            dylibs=["@executable_path/../Frameworks/x.dylib"],
            rpaths=["/opt/homebrew/Cellar/dbus/1.16.2_1/lib"],
            signed=True,
        )
        self.assertEqual(
            engram_release.non_relocatable_dependencies(binary, depth_in_bundle=2), []
        )

    def test_an_rpath_dependency_with_no_in_bundle_rpath_is_refused(self) -> None:
        # The case that genuinely does not resolve on another machine.
        binary = _mach_o(
            ["m"],
            dylibs=["@rpath/QtCore.framework/QtCore"],
            rpaths=["/opt/homebrew/opt/qtbase/lib"],
            signed=True,
        )
        stray = engram_release.non_relocatable_dependencies(binary, depth_in_bundle=2)
        self.assertEqual(len(stray), 1)
        self.assertIn("no in-bundle LC_RPATH", stray[0])

    def test_refuses_a_malformed_binary_rather_than_hanging(self) -> None:
        # `cmdsize` of zero never advances the cursor and `ncmds` comes from the
        # header, so an unvalidated walk can be stalled by its own input --
        # 50 million iterations were measured on a 64-byte file.
        blob = (
            struct.pack("<IiiIIIII", 0xFEEDFACF, 0x0100000C, 0, 2, 0xFFFFFFFF, 16, 0, 0)
            + struct.pack("<II", 0x0C, 0)
            + b"\x00" * 64
        )
        with self.assertRaises(ValueError):
            engram_release.dylib_dependencies(blob)

    def test_is_code_signed_refuses_malformed_input_rather_than_hanging(self) -> None:
        # `dylib_dependencies` has a second guard (the name-offset check) that
        # happens to catch a zero `cmdsize` too, so mutating the size guard did
        # not fail the suite through that path. `is_code_signed` has no such
        # backstop: with the guard removed, this 64-byte input hung for over six
        # seconds; with it, the refusal is immediate.
        blob = (
            struct.pack("<IiiIIIII", 0xFEEDFACF, 0x0100000C, 0, 2, 0xFFFFFFFF, 16, 0, 0)
            + struct.pack("<II", 0x1, 0)
            + b"\x00" * 64
        )
        with self.assertRaises(ValueError):
            engram_release.is_code_signed(blob)

    def test_refuses_an_implausible_fat_header(self) -> None:
        # A chain of fat headers turned a 2 MB file into 2 GB of RSS.
        blob = struct.pack(">II", 0xCAFEBABE, 0xFFFF) + b"\x00" * 256
        with self.assertRaises(ValueError):
            engram_release.dylib_dependencies(blob)

    def test_a_fat_binary_must_have_every_slice_signed(self) -> None:
        # The earlier form returned True for a fat header followed by zeros --
        # and a Qt build for `arm64;x86_64` IS universal, the normal shape for a
        # public macOS release, so the gate would have stopped asserting
        # anything the moment the build went universal.
        self.assertFalse(
            engram_release.is_code_signed(struct.pack(">II", 0xCAFEBABE, 0) + b"\x00" * 512)
        )
        signed = _fat_mach_o([_mach_o(["m"], signed=True)])
        unsigned = _fat_mach_o([_mach_o(["m"], signed=True), _mach_o(["m"], signed=False)])
        self.assertTrue(engram_release.is_code_signed(signed))
        self.assertFalse(engram_release.is_code_signed(unsigned))

    def test_reads_every_slice_of_a_universal_binary(self) -> None:
        # Omitting this was not hypothetical: `/bin/ls` is universal, so the
        # first control reached for could not be parsed at all.
        thin = _mach_o(["main"], dylibs=["/opt/homebrew/lib/libx.dylib"])
        fat = _fat_mach_o([thin])
        self.assertEqual(
            engram_release.non_relocatable_dependencies(fat, depth_in_bundle=2),
            ["/opt/homebrew/lib/libx.dylib"],
        )


def _pe_with_exports(names: list[str]) -> bytes:
    """A minimal PE32+ DLL exporting exactly these names.

    Synthesised, and cross-checked against real Windows DLLs: the parser reads
    `CoreMessagingXP.dll`, `DwmSceneI.dll` and friends from the WindowsAppSDK
    NuGet package and returns their genuine export names, while the managed
    `app.dll` and apphost `app.exe` from a `dotnet publish -r win-x64` return
    zero. That cross-check is what caught the parser reading
    `AddressOfFunctions` (+28) where `AddressOfNames` (+32) belongs -- a
    fixture built from the same wrong layout would have agreed with it.
    """

    section_rva, section_offset = 0x1000, 0x400
    blob = bytearray()

    def rva(offset: int) -> int:
        return section_rva + offset

    # Export directory, then the name-pointer array, then the strings.
    directory = bytearray(40)
    names_array_offset = 40
    strings_offset = names_array_offset + 4 * len(names)
    struct.pack_into("<I", directory, 24, len(names))          # NumberOfNames
    struct.pack_into("<I", directory, 28, rva(strings_offset))  # AddressOfFunctions
    struct.pack_into("<I", directory, 32, rva(names_array_offset))  # AddressOfNames
    blob += directory

    strings = bytearray()
    pointers = bytearray()
    for name in names:
        pointers += struct.pack("<I", rva(strings_offset + len(strings)))
        strings += name.encode() + b"\x00"
    blob += pointers + strings

    optional = bytearray(240)
    struct.pack_into("<H", optional, 0, 0x20B)  # PE32+
    # NumberOfRvaAndSizes. Every real PE sets this -- it is how the reader knows
    # how many data directories exist -- and this fixture used to leave it zero,
    # so it was accepted only because the reader trusted SizeOfOptionalHeader
    # instead. A fixture that is not shaped like the thing it stands in for will
    # keep a parser honest right up until the parser is fixed.
    struct.pack_into("<I", optional, 108, 16)
    struct.pack_into("<II", optional, 112, rva(0), len(blob))  # export directory

    section = bytearray(40)
    section[:8] = b".rdata\x00\x00"
    struct.pack_into("<IIII", section, 8, len(blob), section_rva, len(blob), section_offset)

    header = b"PE\x00\x00" + struct.pack("<HHIIIHH", 0x8664, 1, 0, 0, 0, len(optional), 0x2022)
    image = bytearray(b"MZ" + b"\x00" * 0x3E)
    struct.pack_into("<I", image, 0x3C, 0x40)
    image += header + optional + section
    image += b"\x00" * (section_offset - len(image))
    image += blob
    return bytes(image)


def _pe_with_exports_and_imports(
    exports: list[str],
    imports: list[bytes],
    *,
    break_import_rva: bool = False,
    directory_count: int = 16,
    trailing_directory_garbage: bool = False,
) -> bytes:
    """A minimal PE32+ DLL exporting `exports` and importing `imports`.

    `imports` are raw BYTES, not `str`, so a test can plant a name the loader
    would compare byte-for-byte -- including one that is not ASCII.

    Synthetic, and knowingly so: the import READER is pinned against the four
    real PE images this repository carries, and its output was matched against
    `llvm-objdump` name for name. What these bytes exercise is the surrounding
    policy -- that an unbundled import is refused, and that an unreadable table
    raises -- which no real binary here can demonstrate.
    """

    section_rva, section_offset = 0x1000, 0x400
    blob = bytearray()

    def rva(offset: int) -> int:
        return section_rva + offset

    export_directory_offset = 0
    directory = bytearray(40)
    names_array_offset = 40
    strings_offset = names_array_offset + 4 * len(exports)
    struct.pack_into("<I", directory, 24, len(exports))
    struct.pack_into("<I", directory, 32, rva(names_array_offset))
    blob += directory

    strings = bytearray()
    pointers = bytearray()
    for name in exports:
        pointers += struct.pack("<I", rva(strings_offset + len(strings)))
        strings += name.encode() + b"\x00"
    blob += pointers + strings
    export_size = len(blob) - export_directory_offset

    # Import descriptors: one per name plus the all-zero terminator, then the
    # name strings they point at.
    import_directory_offset = len(blob)
    descriptors = bytearray()
    name_bytes = bytearray()
    names_base = import_directory_offset + 20 * (len(imports) + 1)
    for name in imports:
        entry = bytearray(20)
        struct.pack_into("<I", entry, 12, rva(names_base + len(name_bytes)))
        descriptors += entry
        name_bytes += name + b"\x00"
    descriptors += bytearray(20)  # terminator
    blob += descriptors + name_bytes

    optional = bytearray(240)
    struct.pack_into("<H", optional, 0, 0x20B)
    struct.pack_into("<I", optional, 108, directory_count)  # NumberOfRvaAndSizes
    if trailing_directory_garbage:
        # Bytes sitting where directory 13 (delay-load) would be, BEYOND the
        # declared count. A reader that bounds on SizeOfOptionalHeader instead
        # of the count reads these as a real directory.
        struct.pack_into("<II", optional, 112 + 13 * 8, 0xDEAD0000, 32)
    struct.pack_into("<II", optional, 112, rva(export_directory_offset), export_size)
    if imports or break_import_rva:
        import_rva = 0xDEAD0000 if break_import_rva else rva(import_directory_offset)
        struct.pack_into("<II", optional, 120, import_rva, len(descriptors))

    section = bytearray(40)
    section[:8] = b".rdata\x00\x00"
    struct.pack_into("<IIII", section, 8, len(blob), section_rva, len(blob), section_offset)

    header = b"PE\x00\x00" + struct.pack("<HHIIIHH", 0x8664, 1, 0, 0, 0, len(optional), 0x2022)
    image = bytearray(b"MZ" + b"\x00" * 0x3E)
    struct.pack_into("<I", image, 0x3C, 0x40)
    image += header + optional + section
    image += b"\x00" * (section_offset - len(image))
    image += blob
    return bytes(image)


ENGINE_EXPORTS = [f"eg_symbol_{index}" for index in range(24)]


def _write_xaml_publish(
    root: Path,
    *,
    engine: bool = True,
    exe: bool = True,
    runtimeconfig: bool = True,
    deps: bool = True,
    flattened: bool = True,
    engine_exports: list[str] | None = None,
    engine_imports: list[bytes] | None = None,
) -> Path:
    """A stand-in for what `dotnet publish` writes for the WinUI app."""

    publish = root / "xaml" / "publish"
    publish.mkdir(parents=True)
    if exe:
        (publish / "EngramApp.exe").write_bytes(b"MZ" + b"\x00" * 128)
    (publish / "EngramApp.dll").write_bytes(_pe_with_exports([]))
    if runtimeconfig:
        (publish / "EngramApp.runtimeconfig.json").write_text("{}\n", encoding="utf-8")
    if deps:
        (publish / "EngramApp.deps.json").write_text("{}\n", encoding="utf-8")
    (publish / "Assets").mkdir()
    if engine:
        (publish / "engram_capi.dll").write_bytes(
            _pe_with_exports_and_imports(
                ENGINE_EXPORTS if engine_exports is None else engine_exports,
                engine_imports or [],
            )
        )
    natives = publish / "runtimes" / "win-x64" / "native"
    natives.mkdir(parents=True)
    (natives / "Microsoft.WindowsAppRuntime.Bootstrap.dll").write_bytes(
        _pe_with_exports(["DllGetActivationFactory"])
    )
    if flattened:
        (publish / "Microsoft.WindowsAppRuntime.Bootstrap.dll").write_bytes(
            _pe_with_exports(["DllGetActivationFactory"])
        )
    return publish


class ArchiveXamlTests(unittest.TestCase):
    def test_archives_the_publish_output(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            publish = _write_xaml_publish(root)
            output = engram_release.archive_xaml(
                "0.4.0", "windows", publish, root / "out", COMMIT
            )
            self.assertEqual(output.name, "engram-xaml-windows-v0.4.0.zip")
            # Deliberately NOT in `artifact_names` yet -- see #14230. The
            # archiver is finished; wiring it into the release lane would put a
            # job that cannot pass into the publish job's `needs`.
            self.assertNotIn(output.name, engram_release.artifact_names("0.4.0"))
            with zipfile.ZipFile(output) as archive:
                self.assertIn(
                    "engram-xaml-windows-v0.4.0/Engram/engram_capi.dll",
                    archive.namelist(),
                )

    def test_refuses_output_without_the_engine(self) -> None:
        # .NET probes for native libraries BESIDE the executable, so an app
        # published without the engine there launches with every deck operation
        # silently unavailable -- and `dotnet publish` succeeds either way.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            publish = _write_xaml_publish(root, engine=False)
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_xaml(
                    "0.4.0", "windows", publish, root / "out", COMMIT
                )
            self.assertIn("no engram_capi.dll", str(caught.exception))

    def test_refuses_output_with_no_executable(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            publish = _write_xaml_publish(root, exe=False)
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_xaml(
                    "0.4.0", "windows", publish, root / "out", COMMIT
                )
            self.assertIn("EngramApp.exe apphost", str(caught.exception))

    def test_a_managed_dll_does_not_satisfy_the_engine_check(self) -> None:
        # `EngramApp.dll` is the managed assembly and sits right beside the
        # engine; a check matching any `.dll` would pass on a publish output
        # that never received the native library.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            publish = _write_xaml_publish(root, engine=False)
            self.assertTrue((publish / "EngramApp.dll").is_file())
            with self.assertRaises(ValueError):
                engram_release.archive_xaml(
                    "0.4.0", "windows", publish, root / "out", COMMIT
                )

    def test_refuses_a_hard_link(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            publish = _write_xaml_publish(root)
            secret = root / "outside.txt"
            secret.write_text("TOKEN\n", encoding="utf-8")
            try:
                os.link(secret, publish / "innocuous.dat")
            except OSError:
                self.skipTest("filesystem does not support hard links")
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_xaml(
                    "0.4.0", "windows", publish, root / "out", COMMIT
                )
            self.assertIn("hard link", str(caught.exception))

    def test_refuses_an_engine_that_exports_nothing(self) -> None:
        # `MZ` is not a discriminator: every PE starts with it, including this
        # app's own managed assembly. Copying `EngramApp.dll` over
        # `engram_capi.dll` passed every check this lane had -- an app that
        # launches into a UI where nothing works, on the ONE platform where
        # nobody can run the payload by hand. `build-native.sh`'s `nm` gate has
        # no Windows arm and falls through to "unknown", so nothing else
        # covered it either.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            publish = _write_xaml_publish(root, engine_exports=[])
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_xaml(
                    "0.4.0", "windows", publish, root / "out", COMMIT
                )
            self.assertIn("exports only 0 eg_* symbols", str(caught.exception))

    def test_refuses_a_partially_exporting_engine(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            publish = _write_xaml_publish(root, engine_exports=["eg_a", "eg_b"])
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_xaml(
                    "0.4.0", "windows", publish, root / "out", COMMIT
                )
            self.assertIn("exports only 2", str(caught.exception))

    def test_refuses_an_engine_importing_a_dll_the_payload_does_not_carry(self) -> None:
        # A PE names its imports without paths, so the loader searches the
        # executable's directory, then the system directories, then PATH. A Qt
        # DLL present only on the build machine therefore produces a payload
        # that launches for whoever built it and for nobody else -- the Windows
        # form of the failure the macOS lane catches by walking load commands.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            publish = _write_xaml_publish(
                root, engine_imports=[b"qt6core.dll", b"kernel32.dll"]
            )
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_xaml(
                    "0.4.0", "windows", publish, root / "out", COMMIT
                )
            message = str(caught.exception)
            self.assertIn("qt6core.dll", message)
            # kernel32 is Windows'\''s to provide, so naming it would be noise.
            self.assertNotIn("kernel32", message)

    def test_accepts_an_engine_whose_imports_are_bundled_or_from_windows(self) -> None:
        # The other side of the boundary: the guard must not refuse a payload
        # that is genuinely self-contained, or it would block every release.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            publish = _write_xaml_publish(
                root, engine_imports=[b"kernel32.dll", b"EngramApp.dll"]
            )
            archive = engram_release.archive_xaml(
                "0.4.0", "windows", publish, root / "out", COMMIT
            )
            self.assertTrue(archive.is_file())

    def test_accepts_the_windows_crypto_primitive_without_bundling_it(self) -> None:
        # Rust's Windows entropy support imports bcryptprimitives directly.
        # It is supplied by Windows, unlike the deployable MSVC runtime, so
        # the archive may stay self-contained without copying an OS DLL.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            publish = _write_xaml_publish(
                root, engine_imports=[b"bcryptprimitives.dll", b"kernel32.dll"]
            )
            archive = engram_release.archive_xaml(
                "0.4.0", "windows", publish, root / "out", COMMIT
            )
            self.assertTrue(archive.is_file())

    def test_refuses_output_missing_its_runtime_metadata(self) -> None:
        for kwargs, expected in [
            ({"runtimeconfig": False}, "runtimeconfig"),
            ({"deps": False}, "deps.json"),
        ]:
            with self.subTest(**kwargs):
                with tempfile.TemporaryDirectory() as tmp:
                    root = Path(tmp)
                    publish = _write_xaml_publish(root, **kwargs)
                    with self.assertRaises(ValueError) as caught:
                        engram_release.archive_xaml(
                            "0.4.0", "windows", publish, root / "out", COMMIT
                        )
                    self.assertIn(expected, str(caught.exception))

    def test_refuses_natives_left_only_under_runtimes(self) -> None:
        # `FlattenNativeRuntimeDlls` copies the WindowsAppSDK natives beside the
        # executable because the unpackaged bootstrap looks for them there --
        # but it runs into `$(OutDir)` and this lane archives `$(PublishDir)`.
        # The csproj guards its `.pri` and `.xbf` against exactly this and never
        # guarded the natives.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            publish = _write_xaml_publish(root, flattened=False)
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_xaml(
                    "0.4.0", "windows", publish, root / "out", COMMIT
                )
            message = str(caught.exception)
            self.assertIn("only under runtimes/win-x64/native", message)
            self.assertIn("Bootstrap", message)

    def test_an_incidental_exe_does_not_stand_in_for_the_apphost(self) -> None:
        # `UseAppHost=false`, or an apphost the SDK declined to generate,
        # produces exactly this shape: a publish output with some `.exe` in it
        # and nothing launchable.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            publish = _write_xaml_publish(root, exe=False)
            (publish / "createdump.exe").write_bytes(b"MZ" + b"\x00" * 128)
            with self.assertRaises(ValueError) as caught:
                engram_release.archive_xaml(
                    "0.4.0", "windows", publish, root / "out", COMMIT
                )
            self.assertIn("EngramApp.exe apphost", str(caught.exception))

    def test_xaml_is_windows_only(self) -> None:
        # Not a scoping choice: WinUI's markup compiler is a Windows-native
        # tool, so `dotnet` restores and type-checks elsewhere and then stops.
        self.assertEqual(sorted(engram_release.XAML_TARGETS), ["windows"])
        with self.assertRaises(ValueError):
            engram_release.xaml_artifact_name("0.4.0", "macos")


class CommandLineTests(unittest.TestCase):
    def test_validate_succeeds(self) -> None:
        self.assertEqual(
            engram_release.main(
                ["validate", "--version", "0.3.0", "--tag", "engram-v0.3.0"]
            ),
            0,
        )

    def test_validate_reports_a_mismatch_without_a_traceback(self) -> None:
        self.assertEqual(
            engram_release.main(
                ["validate", "--version", "0.3.0", "--tag", "engram-v9.9.9"]
            ),
            1,
        )

    def test_artifact_names_lists_the_payloads(self) -> None:
        self.assertEqual(
            engram_release.main(["artifact-names", "--version", "0.3.0"]), 0
        )



class PeImportTests(unittest.TestCase):
    """The PE import reader, measured against real Windows binaries.

    Fixtures I construct from my own reading of the format cannot test that
    reading -- a struct built from the same wrong offset agrees with the parser
    exactly. This repository happens to carry four genuine PE images, so the
    parser is checked against those, and its output was separately confirmed to
    match `llvm-objdump --private-headers` name for name.
    """

    REPO_ROOT = Path(__file__).resolve().parents[3]

    GO_EXE = "code/programs/go/build-tool/build-tool.exe"
    NODE_ADDON = "code/packages/typescript/bitset-native/bitset_native_node.node"

    def read(self, relative: str) -> bytes:
        path = self.REPO_ROOT / relative
        if not path.exists():  # pragma: no cover - guards a moved fixture
            self.skipTest(f"missing PE fixture: {relative}")
        return path.read_bytes()

    def test_reads_the_imports_of_a_real_go_executable(self):
        # Go links its runtime statically and reaches the OS through syscalls,
        # so a Go binary importing anything beyond kernel32 would mean the
        # parser invented an entry.
        self.assertEqual(
            engram_release.pe_imported_libraries(self.read(self.GO_EXE)),
            ["kernel32.dll"],
        )

    def test_reads_the_imports_of_a_real_node_addon(self):
        # Verified against `llvm-objdump --private-headers`, which reports these
        # same seven in this same order (and spells two of them in a different
        # case, which is why the reader lowercases).
        self.assertEqual(
            engram_release.pe_imported_libraries(self.read(self.NODE_ADDON)),
            [
                "node.exe",
                "api-ms-win-core-synch-l1-2-0.dll",
                "kernel32.dll",
                "ntdll.dll",
                "vcruntime140.dll",
                "api-ms-win-crt-runtime-l1-1-0.dll",
                "api-ms-win-crt-heap-l1-1-0.dll",
            ],
        )

    def test_rejects_input_that_is_not_a_pe(self):
        for payload in (b"", b"MZ", b"not a pe at all", b"\x7fELF\x02\x01\x01"):
            with self.assertRaises(ValueError):
                engram_release.pe_imported_libraries(payload)

    def test_system_dlls_need_no_bundling(self):
        # The Go binary needs nothing shipped beside it. If this ever reports a
        # finding, either the allowlist lost a name or the reader gained one.
        self.assertEqual(
            engram_release.non_relocatable_pe_imports(self.read(self.GO_EXE), []),
            [],
        )

    def test_reports_an_import_that_is_neither_bundled_nor_from_windows(self):
        binary = self.read(self.NODE_ADDON)
        # `vcruntime140.dll` is redistributable, not part of Windows -- exactly
        # the class of dependency that resolves from the build machine's PATH
        # and is absent everywhere else.
        self.assertIn(
            "vcruntime140.dll",
            engram_release.non_relocatable_pe_imports(binary, []),
        )
        self.assertNotIn(
            "vcruntime140.dll",
            engram_release.non_relocatable_pe_imports(binary, ["vcruntime140.dll"]),
        )

    def test_bundled_names_match_case_insensitively(self):
        # Windows resolves imports case-insensitively, so a check that treats
        # `NODE.EXE` and `node.exe` as different names would refuse a bundle the
        # loader accepts -- and, worse, accept one it does not.
        binary = self.read(self.NODE_ADDON)
        self.assertNotIn(
            "node.exe",
            engram_release.non_relocatable_pe_imports(binary, ["NODE.EXE"]),
        )

    def test_api_set_names_are_matched_by_prefix(self):
        # API-set names carry version numbers that move between Windows
        # releases, so an exact list would fail closed on a newer runner.
        self.assertTrue(engram_release.is_windows_system_dll("api-ms-win-core-synch-l1-2-0.dll"))
        self.assertTrue(engram_release.is_windows_system_dll("ext-ms-win-anything-l9-9-9.dll"))
        self.assertTrue(engram_release.is_windows_system_dll("KERNEL32.DLL"))
        self.assertTrue(engram_release.is_windows_system_dll("bcryptprimitives.dll"))
        self.assertFalse(engram_release.is_windows_system_dll("qt6core.dll"))
        self.assertFalse(engram_release.is_windows_system_dll("engram_capi.dll"))

    def test_a_qt_payload_shape_is_reported_through_the_real_function(self):
        # The motivating case, and it goes through `non_relocatable_pe_imports`
        # rather than re-implementing the filter inline -- a test that
        # reproduces the rule it is checking passes when the rule is wrong.
        binary = _pe_with_exports_and_imports(
            ["eg_a"], [b"qt6core.dll", b"qt6gui.dll", b"kernel32.dll", b"engram_capi.dll"]
        )
        self.assertEqual(
            engram_release.non_relocatable_pe_imports(binary, ["engram_capi.dll"]),
            ["qt6core.dll", "qt6gui.dll"],
        )

    def test_a_non_ascii_import_name_cannot_lowercase_into_the_allowlist(self):
        # U+212A KELVIN SIGN lowercases to ASCII `k`, so `\u212aERNEL32.DLL`
        # used to report itself as `kernel32.dll`: matched the system allowlist,
        # dropped out of the check, and misreported what the image imports --
        # while the loader would look for that literal name and fail.
        binary = _pe_with_exports_and_imports(
            ["eg_a"], ["\u212aERNEL32.DLL".encode("utf-8"), b"qt6core.dll"]
        )
        with self.assertRaises(ValueError) as caught:
            engram_release.pe_imported_libraries(binary)
        self.assertIn("could not read", str(caught.exception))

    def test_an_unresolvable_import_directory_raises_rather_than_reporting_none(self):
        # The dangerous direction is returning FEWER names than the loader
        # resolves, because that reads as "relocatable". A directory RVA that
        # points at no section is exactly that, so it raises.
        binary = _pe_with_exports_and_imports(["eg_a"], [], break_import_rva=True)
        with self.assertRaises(ValueError) as caught:
            engram_release.pe_imported_libraries(binary)
        self.assertIn("resolves to no section", str(caught.exception))

    def test_directories_beyond_the_declared_count_are_not_read(self):
        # `NumberOfRvaAndSizes`, not `SizeOfOptionalHeader`, says how many data
        # directories exist. An image may declare a full-size optional header
        # and only a couple of directories; reading past the count picks up
        # whatever bytes follow. Here that garbage would parse as a delay-load
        # directory whose RVA resolves to nothing -- and, because an unreadable
        # table now raises, would REJECT a perfectly good image.
        binary = _pe_with_exports_and_imports(
            ["eg_a"],
            [b"kernel32.dll"],
            directory_count=2,
            trailing_directory_garbage=True,
        )
        self.assertEqual(
            engram_release.pe_imported_libraries(binary), ["kernel32.dll"]
        )

    def test_the_export_reader_shares_the_header_walk(self):
        # It used to carry its own copy, and the two had already drifted: only
        # one bounded the offset it computed. This asserts the shared helper is
        # actually used, since a docstring saying so is not evidence.
        source = inspect.getsource(engram_release.pe_exported_names)
        self.assertIn("_pe_image(binary)", source)
        self.assertNotIn("missing PE signature", source)



if __name__ == "__main__":
    unittest.main()
