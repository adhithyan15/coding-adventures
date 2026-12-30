"""Tests for code/scripts/toolchain_pins.py.

Each test builds a throwaway git repository holding just a mise.toml, a pins
file and the workflow or BUILD text under test, because the checker lists
files with ``git ls-files`` exactly as it does in CI.
"""

from __future__ import annotations

import contextlib
import io
import json
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS_DIR))

import toolchain_pins as pins

MISE = """
[tools]
go = "1.26.1"
python = "3.13.17"
node = "22.23.5"
rust = "1.99.1"
uv = "0.13.7"
"""

PINS = {
    "schema_version": 1,
    "ci_only": {"elixir": "1.18.4", "erlang": "27.3.4.11"},
    "rust_nightly": "nightly-2026-11-10",
    "bundler": "4.0.24",
    "deviations": [],
}

GOOD_WORKFLOW = """
name: ok
jobs:
  build:
    strategy:
      matrix:
        include:
          - os: ubuntu-latest
            python-version: '3.13.17'
    steps:
      - uses: actions/setup-python@abc
        with:
          python-version: ${{ matrix.python-version }}
      - name: Set up Rust
        uses: ./.github/actions/rust-toolchain
        with:
          toolchain: "1.99.1"
      - uses: ./.github/actions/setup-uv
        with:
          version: "0.13.7"
      - uses: erlef/setup-beam@abc
        with:
          elixir-version: '1.18.4'
          otp-version: '27.3.4.11'
      - run: |
          cargo +nightly-2026-11-10 miri test
          gem install bundler --version 4.0.24
"""


# Each of these runs our action with a floating toolchain. `{u}` is its path.
YAML_SPELLINGS = {
    "space before the colon": "- uses : {u}\n  with:\n    toolchain : stable",
    "quoted keys": '- "uses": {u}\n  "with":\n    "toolchain": stable',
    "flow mapping": "- {{uses: {u}, with: {{toolchain: stable}}}}",
    "folded block scalar": "- uses: >-\n    {u}\n  with:\n    toolchain: stable",
    "literal block scalar": "- uses: |\n    {u}\n  with:\n    toolchain: |-\n      stable",
    "anchor and alias": ("- name: &u {u}\n  run: 'true'\n"
                         "- uses: *u\n  with:\n    toolchain: stable"),
    "anchored uses": "- uses: &u {u}\n  with: &w\n    toolchain: stable",
    "explicit tag": "- uses: !!str {u}\n  with:\n    toolchain: !!str stable",
    "explicit key": "- ? uses\n  : {u}\n  with:\n    toolchain: stable",
    "escaped key": '- "\\x75ses": {u}\n  with:\n    toolchain: stable',
}
PATH_ALIASES = (
    "./.github/actions/rust-toolchain",
    "./.github/./actions/rust-toolchain",
    "./.github//actions/rust-toolchain",
    ".//.github/actions/rust-toolchain",
    "././.github/actions/rust-toolchain",
    "./.github/actions/x/../rust-toolchain",
    "./code/../.github/actions/rust-toolchain",
)


class RepoCase(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name)
        subprocess.run(["git", "init", "-q"], cwd=self.root, check=True)
        self.write("mise.toml", MISE)
        self.write_pins(PINS)

    def tearDown(self) -> None:
        self._tmp.cleanup()

    def write(self, rel: str, text: str) -> None:
        path = self.root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(textwrap.dedent(text), encoding="utf-8")
        subprocess.run(["git", "add", rel], cwd=self.root, check=True)

    def write_pins(self, data: dict) -> None:
        self.write("code/specs/data/toolchain-pins.json", json.dumps(data))

    def messages(self) -> list[str]:
        return [str(f) for f in pins.check(self.root)]


class MiseTests(RepoCase):
    def test_clean_repository_passes(self) -> None:
        self.write(".github/workflows/ok.yml", GOOD_WORKFLOW)
        self.assertEqual(self.messages(), [])

    def test_floating_mise_values_are_rejected(self) -> None:
        for value in ("latest", "stable", "lts", "3.13"):
            with self.subTest(value=value):
                self.write("mise.toml", f'[tools]\npython = "{value}"\n')
                self.assertTrue(
                    any("mise.toml" in m and "python" in m for m in self.messages())
                )

    def test_two_part_gradle_release_is_exact(self) -> None:
        self.write("mise.toml", MISE + 'gradle = "8.14"\n')
        self.assertEqual(self.messages(), [])

    def test_a_tool_cannot_be_pinned_twice(self) -> None:
        data = dict(PINS, ci_only={"go": "1.26.1"})
        self.write_pins(data)
        self.assertTrue(any("both mise.toml and ci_only" in m for m in self.messages()))


class WorkflowTests(RepoCase):
    def test_mismatch_with_mise_is_reported_with_its_line(self) -> None:
        self.write(".github/workflows/a.yml", """
            jobs:
              x:
                steps:
                  - uses: actions/setup-go@abc
                    with:
                      go-version: '1.26.2'
            """)
        [message] = self.messages()
        self.assertIn(".github/workflows/a.yml:7:", message)
        self.assertIn("differs from go = '1.26.1'", message)

    def test_range_versions_are_rejected(self) -> None:
        self.write(".github/workflows/a.yml", """
            jobs:
              x:
                steps:
                  - uses: actions/setup-node@abc
                    with:
                      node-version: 22
                  - uses: actions/setup-node@abc
                    with:
                      node-version: '22.23'
            """)
        major, minor = self.messages()
        self.assertIn("not an exact version", major)
        self.assertIn("missing the patch component", minor)

    def test_matrix_literals_are_checked(self) -> None:
        self.write(".github/workflows/a.yml", """
            jobs:
              x:
                strategy:
                  matrix:
                    include:
                      - python-version: '3.12'
            """)
        self.assertEqual(len(self.messages()), 1)

    def test_a_reasoned_deviation_is_accepted_and_a_stale_one_is_not(self) -> None:
        self.write(".github/workflows/a.yml", """
            jobs:
              x:
                steps:
                  - uses: actions/setup-node@abc
                    with:
                      node-version: "20.20.2"
            """)
        deviation = {"file": ".github/workflows/a.yml", "input": "node-version",
                     "value": "20.20.2", "reason": "deliberately old"}
        stale = dict(deviation, value="18.0.0")
        self.write_pins(dict(PINS, deviations=[deviation]))
        self.assertEqual(self.messages(), [])
        self.write_pins(dict(PINS, deviations=[deviation, stale]))
        [message] = self.messages()
        self.assertIn("matches nothing", message)

    def test_a_deviation_needs_a_reason(self) -> None:
        self.write(".github/workflows/a.yml", """
            jobs:
              x:
                steps:
                  - uses: actions/setup-node@abc
                    with:
                      node-version: "20.20.2"
            """)
        deviation = {"file": ".github/workflows/a.yml", "input": "node-version",
                     "value": "20.20.2", "reason": ""}
        self.write_pins(dict(PINS, deviations=[deviation]))
        self.assertTrue(any("needs a reason" in m for m in self.messages()))

    def test_rust_toolchain_and_uv_need_an_explicit_version(self) -> None:
        self.write(".github/workflows/a.yml", """
            jobs:
              x:
                steps:
                  - uses: ./.github/actions/rust-toolchain
                  - name: uv
                    uses: ./.github/actions/setup-uv
                    with:
                      enable-cache: true
            """)
        messages = self.messages()
        self.assertEqual(len(messages), 2)
        self.assertTrue(any("without `toolchain:`" in m for m in messages))
        self.assertTrue(any("without `version:`" in m for m in messages))

    def test_every_spelling_of_the_local_rust_action_is_checked(self) -> None:
        for spelling in (
            '"./.github/actions/rust-toolchain"',
            "'./.github/actions/rust-toolchain'",
            "./.github/actions/rust-toolchain/",
            '"./.github/actions/rust-toolchain/"  # ours',
        ):
            for body, wanted in (
                ("", "without `toolchain:`"),
                ("\n  with:\n    toolchain: stable", "'stable'"),
                ('\n  with:\n    toolchain: "1.98.0"', "differs from rust"),
            ):
                with self.subTest(uses=spelling, body=body):
                    step = f"- uses: {spelling}{body}"
                    self.write(".github/workflows/a.yml",
                               f"jobs:\n x:\n  steps:\n{textwrap.indent(step, '   ')}\n")
                    (message,) = self.messages()
                    self.assertIn(wanted, message)

    def test_every_spelling_of_the_local_uv_action_is_checked(self) -> None:
        for spelling in (
            '"./.github/actions/setup-uv"',
            "'./.github/actions/setup-uv'",
            "./.github/actions/setup-uv/",
            '"./.github/actions/setup-uv/"  # ours',
        ):
            for body, wanted in (
                ("", "without `version:`"),
                ("\n  with:\n    version: latest", "'latest'"),
                ('\n  with:\n    version: "0.13.6"', "differs from uv"),
            ):
                with self.subTest(uses=spelling, body=body):
                    step = f"- uses: {spelling}{body}"
                    self.write(".github/workflows/a.yml",
                               f"jobs:\n x:\n  steps:\n{textwrap.indent(step, '   ')}\n")
                    (message,) = self.messages()
                    self.assertIn(wanted, message)

    def test_third_party_refs_parse_the_same_quoted_or_not(self) -> None:
        for spelling in (
            "dart-lang/setup-dart@abc",
            "'dart-lang/setup-dart@abc'",
            '"dart-lang/setup-dart@abc" # note',
            "Dart-Lang/Setup-Dart@abc",
        ):
            with self.subTest(uses=spelling):
                step = f"- uses: {spelling}\n  with:\n    sdk: latest"
                self.write_steps(step)
                (message,) = self.messages()
                self.assertIn("'latest'", message)

    def write_steps(self, steps: str, head: str = "") -> None:
        self.write(".github/workflows/a.yml",
                   f"{head}jobs:\n x:\n  steps:\n{textwrap.indent(steps, '   ')}\n")

    def test_every_yaml_spelling_of_a_step_is_checked(self) -> None:
        for label, template in YAML_SPELLINGS.items():
            with self.subTest(spelling=label):
                self.write_steps(template.format(u=pins.RUST_ACTION))
                (message,) = self.messages()
                self.assertIn("'stable'", message)

    def test_every_path_alias_of_the_local_action_is_checked(self) -> None:
        for alias in PATH_ALIASES:
            for body, wanted in (
                ("", "without `toolchain:`"),
                ('\n  with:\n    toolchain: "1.98.0"', "differs from rust"),
            ):
                with self.subTest(uses=alias, body=body):
                    self.write_steps(f"- uses: {alias}{body}")
                    (message,) = self.messages()
                    self.assertIn(wanted, message)

    def test_an_input_must_be_under_with(self) -> None:
        for body in (
            "env:\n    toolchain: 1.99.1",
            "with:\n    components: clippy\n  env:\n    toolchain: 1.99.1",
            "with:\n    toolchain:",
            "with:\n    toolchain: ~",
            "with:\n    toolchain: [1.99.1]",
        ):
            with self.subTest(body=body):
                self.write_steps(f"- uses: {pins.RUST_ACTION}\n  {body}")
                (message,) = self.messages()
                self.assertIn("without `toolchain:`", message)

    def test_the_only_accepted_toolchain_expression_is_rust_version(self) -> None:
        step = f"- uses: {pins.RUST_ACTION}\n  with:\n    toolchain: "
        defined = 'env:\n RUST_VERSION: "1.99.1"\n'
        self.write_steps(step + "${{ env.RUST_VERSION }}", defined)
        self.assertEqual(self.messages(), [])
        for head, expression in (
            ("", "${{ env.RUST_VERSION }}"),
            (defined, "${{ env.OTHER }}"),
            (defined, "${{ matrix.rust }}"),
            (defined, "${{ env.RUST_VERSION || 'stable' }}"),
        ):
            with self.subTest(expression=expression, head=head):
                self.write_steps(step + expression, head)
                (message,) = self.messages()
                self.assertIn("cannot be checked", message)

    def test_list_values_and_merged_mappings_are_checked(self) -> None:
        self.write(".github/workflows/a.yml", """
            jobs:
              x:
                strategy:
                  matrix:
                    python-version: ['3.13.17', '3.12']
              y:
                steps:
                  - &uv
                    uses: ./.github/actions/setup-uv
                    with:
                      version: "0.13.7"
                  - <<: *uv
                    with:
                      version: "0.13.6"
            """)
        matrix, uv = self.messages()
        self.assertIn("a.yml:6:", matrix)
        self.assertIn("'0.13.6'", uv)

    def test_a_workflow_that_cannot_be_parsed_is_reported(self) -> None:
        for text in ("jobs: [\n", "jobs: !unknown x\n", "a: 1\n---\nb: 2\n"):
            with self.subTest(text=text):
                self.write(".github/workflows/a.yml", text)
                (message,) = self.messages()
                self.assertIn("cannot parse this workflow", message)

    def test_version_key_outside_setup_uv_is_not_a_toolchain(self) -> None:
        self.write(".github/workflows/a.yml", """
            jobs:
              x:
                outputs:
                  version: latest
                steps:
                  - uses: some/other-action@abc
                    with:
                      version: latest
            """)
        self.assertEqual(self.messages(), [])

    def test_uses_after_with_still_names_the_step(self) -> None:
        self.write(".github/workflows/a.yml", """
            jobs:
              x:
                steps:
                  - with:
                      version: "latest"
                    uses: ./.github/actions/setup-uv
            """)
        self.assertTrue(any("'latest'" in m for m in self.messages()))

    def test_undated_nightly_toolchain_input_is_rejected(self) -> None:
        self.write(".github/workflows/a.yml", """
            jobs:
              x:
                steps:
                  - uses: ./.github/actions/rust-toolchain
                    with:
                      toolchain: nightly
            """)
        self.assertTrue(any("nightly" in m for m in self.messages()))

    def test_rust_version_env_is_checked(self) -> None:
        self.write(".github/workflows/a.yml", """
            env:
              RUST_VERSION: "1.98"
            """)
        self.assertTrue(any("RUST_VERSION" in m for m in self.messages()))


class ShellTests(RepoCase):
    def test_floating_shell_commands_are_rejected_everywhere(self) -> None:
        cases = {
            "code/packages/rust/a/BUILD": "rustup run stable cargo build\n",
            "code/packages/rust/a/BUILD_windows": "cargo +stable test\n",
            "code/scripts/miri.sh": "cargo +nightly miri test\n",
            ".github/workflows/a.yml": "jobs:\n  x:\n    steps:\n      - run: rustup toolchain install stable\n",
            "code/packages/ruby/a/BUILD": "gem install bundler\n",
        }
        for rel, text in cases.items():
            with self.subTest(rel=rel):
                self.write(rel, text)
                self.assertTrue(any(m.startswith(rel + ":") for m in self.messages()))
                (self.root / rel).unlink()
                subprocess.run(["git", "rm", "-q", "--cached", rel], cwd=self.root, check=True)

    def test_comments_and_pinned_forms_are_allowed(self) -> None:
        self.write("code/packages/rust/a/BUILD",
                   "# rustup run stable cargo build used to be here\n"
                   "cargo +nightly-2026-11-10 miri test\n"
                   "gem install bundler -v 4.0.24\n")
        self.write("code/packages/rust/a/BUILD_windows",
                   "REM rustup run stable cargo build\n:: cargo +stable test\n")
        self.assertEqual(self.messages(), [])


class GapTests(RepoCase):
    """One group per gap of issue #23746; each passes a bad pin to the old checker."""

    def workflow(self, steps: str, head: str = "") -> list[str]:
        self.write(".github/workflows/a.yml",
                   f"{head}jobs:\n x:\n  steps:\n{textwrap.indent(steps, '   ')}\n")
        return self.messages()

    def run_step(self, script: str, head: str = "", shell: str = "bash") -> list[str]:
        step = f"- shell: {shell}\n  run: |\n{textwrap.indent(script, '    ')}"
        return self.workflow(step, head)

    def action_step(self, uses: str) -> str:
        return f'- uses: {uses}\n  with:\n    toolchain: "1.98.0"'

    def assert_reports(self, messages: list[str], wanted: str) -> None:
        self.assertTrue(any(wanted in m for m in messages), messages)

    def test_gap_1_the_action_path_in_another_case(self) -> None:
        for uses in ("./.github/actions/Rust-Toolchain", "./.GitHub/Actions/RUST-TOOLCHAIN",
                     "./.github/actions/rust-toolchain."):
            with self.subTest(uses=uses):
                self.assert_reports(self.workflow(self.action_step(uses)), "differs from rust")

    def test_gap_2_the_action_path_with_backslashes(self) -> None:
        for uses in (".\\.github\\actions\\rust-toolchain",
                     "./.github\\actions\\rust-toolchain",
                     ".\\.github\\actions\\x\\..\\rust-toolchain"):
            with self.subTest(uses=uses):
                self.assert_reports(self.workflow(self.action_step(uses)), "differs from rust")

    def test_gap_3_a_repository_qualified_self_reference(self) -> None:
        for uses in (
            "adhithyan15/coding-adventures/.github/actions/rust-toolchain@main",
            "Adhithyan15/Coding-Adventures/.github//actions/./Rust-Toolchain@0123abc",
        ):
            with self.subTest(uses=uses):
                self.assert_reports(self.workflow(self.action_step(uses)), "differs from rust")
        self.assertEqual(self.workflow(self.action_step(
            "someone/coding-adventures/.github/actions/rust-toolchain@main")), [])

    def test_gap_4_rust_version_written_to_github_env(self) -> None:
        for script in (
            "echo RUST_VERSION=1.98.0 >> $GITHUB_ENV",
            'echo "RUST_VERSION=1.98.0" >> "$GITHUB_ENV"',
            "echo rust_version=1.98.0 >> ${GITHUB_ENV}",
            '{\n  echo "RUST_VERSION<<E"\n  echo 1.98.0\n  echo E\n} >> "$GITHUB_ENV"',
            '"RUST_VERSION=1.98.0" >> $env:GITHUB_ENV',
            'echo "RUSTUP_TOOLCHAIN=1.100.0" >> "${{ github.env }}"',
        ):
            with self.subTest(script=script):
                self.assert_reports(self.run_step(script), "overrides the checked pin")
        indirect = ('- env:\n    LINE: RUST_VERSION=1.98.0\n'
                    '  run: echo "$LINE" >> "$GITHUB_ENV"')
        self.assert_reports(self.workflow(indirect), "overrides the checked pin")

    def test_gap_4_a_name_built_at_run_time_cannot_precede_a_reader(self) -> None:
        head = 'env:\n RUST_VERSION: "1.99.1"\n'
        writer = '- run: echo "$A$B" >> "$GITHUB_ENV"\n'
        for reader in (
            f"- uses: {pins.RUST_ACTION}\n  with:\n    toolchain: ${{{{ env.RUST_VERSION }}}}",
            '- run: rustup default "$RUST_VERSION"\n  shell: bash',
        ):
            with self.subTest(reader=reader):
                self.assert_reports(self.workflow(writer + reader, head), "cannot be checked")
                self.assertEqual(self.workflow(reader + "\n" + writer, head), [])

    def test_gap_5_merge_key_expansion_is_capped(self) -> None:
        # Each level merges the previous one ten times: 10**12 pairs in 13 lines.
        bomb = "a0: &a0 {k: v}\n" + "".join(
            f"a{n}: &a{n}\n  <<: [{', '.join([f'*a{n - 1}'] * 10)}]\n" for n in range(1, 13))
        for text in (bomb, "a: &a\n  <<: *a\n"):
            with self.subTest(size=len(text)):
                self.write(".github/workflows/a.yml", text)
                (message,) = self.messages()
                self.assertIn("expand past", message)

    def test_gap_5_deep_nesting_is_reported_not_crashed_on(self) -> None:
        self.write(".github/workflows/a.yml", "a: " + "[" * 5000 + "]" * 5000 + "\n")
        (message,) = self.messages()
        self.assertIn("cannot parse this workflow", message)

    def test_gap_6_inline_rustup_versions(self) -> None:
        for script in (
            "rustup toolchain install 1.98.0 --profile minimal",
            "rustup default 1.98.0",
            "rustup toolchain install 1.99.1 1.98.0",
            "rustup toolchain install --profile minimal \\\n  1.98.0",
            "RUSTUP_TOOLCHAIN=1.98.0 cargo build",
            "cargo +1.98.0 build",
        ):
            with self.subTest(script=script):
                self.assert_reports(self.run_step(script), "'1.98.0' is not the pinned")
        env = "- run: cargo build\n  env:\n    RUSTUP_TOOLCHAIN: '1.98.0'"
        self.assert_reports(self.workflow(env), "'1.98.0' is not the pinned")

    def test_gap_7_unpinned_rustup_invocations(self) -> None:
        for script in (
            "rustup default stable",
            "rustup override set nightly",
            "rustup toolchain add beta",
            "rustup update",
            "rustup install stable",
            "rustup toolchain install",
            "rustup -q default stable",
            '"rustup" default \'stable\'',
            "ru\\\nstup default stable",
            "# note \\\nrustup default stable",
            "sudo /root/.cargo/bin/rustup default stable",
            'bash -c "rustup default stable"',
            "true && (rustup default stable) 2>&1",
            "& rustup.exe default stable",
            "rustup run beta cargo build",
            "rustup component add clippy --toolchain stable",
            "curl x | sh -s -- -y --default-toolchain=stable",
            "cargo +beta build",
            '"$CARGO" +beta build',
            "rustc +nightly -V",
            'rustup default "$CHANNEL"',
            "rustup default ${{ matrix.rust }}",
            "rustup default $(cat channel)",
            'rustup "$VERB" stable',
            "cat channel | xargs rustup default",
            '$env:RUSTUP_TOOLCHAIN = "stable"',
            'rustup default "$RUST_VERSION"',  # not defined in any env:
        ):
            with self.subTest(script=script):
                self.assert_reports(self.run_step(script), "rustup: toolchain")
        shell = "- run: echo\n  shell: rustup run beta bash {0}"
        self.assert_reports(self.workflow(shell), "'beta'")

    def test_gap_7_pinned_and_harmless_commands_pass(self) -> None:
        script = textwrap.dedent("""\
            # rustup default stable
            rustup toolchain install 1.99.1 --profile minimal --component clippy,llvm-tools 2>&1
            rustup default 1.99.1  # then stable never
            rustup default 1.99.1-x86_64-pc-windows-gnu >> log
            rustup +nightly-2026-11-10 component add rust-src
            rustup target add wasm32-unknown-unknown
            rustup default "$RUST_VERSION"
            cargo +${{ env.RUST_VERSION }} build
            command -v rustup && rustup show && date +%s && chmod +x f
            """)
        self.assertEqual(self.run_step(script, 'env:\n RUST_VERSION: "1.99.1"\n'), [])

    def test_gap_7_an_expression_env_hides_rust_version(self) -> None:
        head = 'env:\n RUST_VERSION: "1.99.1"\n'
        step = '- run: rustup default "$RUST_VERSION"\n  env: ${{ fromJSON(x) }}'
        self.assert_reports(self.workflow(step, head), "'$RUST_VERSION'")
        unset = "- run: cargo build\n  env:\n    RUSTUP_TOOLCHAIN: ${{ env.RUST_VERSION }}"
        self.assert_reports(self.workflow(unset), "which is not set")

    def test_composite_actions_are_read_too(self) -> None:
        self.write(".github/actions/mine/action.yml", """
            runs:
              using: composite
              steps:
                - run: rustup default stable
                  shell: bash
                - uses: ./.github/actions/rust-toolchain
            """)
        messages = self.messages()
        self.assert_reports(messages, "rustup: toolchain 'stable'")
        self.assert_reports(messages, "without `toolchain:`")

    def test_gap_4_a_script_may_not_reassign_the_variables(self) -> None:
        head = 'env:\n RUST_VERSION: "1.99.1"\n'
        for script in (
            'RUST_VERSION=stable\nrustup default "$RUST_VERSION"',
            "export RUST_VERSION=stable",
            '$env:RUST_VERSION = "stable"',
            ': "${RUST_VERSION:=stable}"',
            "read RUST_VERSION < channel",
            "for RUST_VERSION in stable; do true; done",
            "unset RUSTUP_TOOLCHAIN",
            "read -r RUSTUP_TOOLCHAIN < channel",
        ):
            with self.subTest(script=script):
                self.assert_reports(self.run_step(script, head), "may only read")

    def test_gap_4_other_ways_to_write_or_read(self) -> None:
        head = 'env:\n RUST_VERSION: "1.99.1"\n'
        for script in (
            'echo "RUST_VERSION=1.98.0" >> "${{ github[\'env\'] }}"',
            'echo "$LINE" >> "$GITHUB_ENV"',
        ):
            with self.subTest(script=script):
                env = "env:\n LINE: RUST_VERSION=1.98.0\n" if "LINE" in script else ""
                self.assert_reports(self.run_step(script, env), "overrides the checked pin")
        writer = '- run: echo "$A$B" >> "$GITHUB_ENV"\n'
        for first in (writer, "- uses: ./code/my-action\n"):
            for reader in (
                "- run: ./build.sh\n  env:\n    TC: ${{ env.RUST_VERSION }}",
                '- run: TC=$RUST_VERSION ./build.sh',
                "- run: echo\n  shell: rustup run $RUST_VERSION bash {0}",
                '- run: echo $env:rust_version',
            ):
                with self.subTest(first=first, reader=reader):
                    self.assert_reports(self.workflow(first + reader, head), "cannot be checked")

    def test_gap_4_an_empty_or_matrix_rust_version_is_not_a_pin(self) -> None:
        head = 'env:\n RUST_VERSION: "1.99.1"\n'
        empty = "- run: rustup default $RUST_VERSION\n  env:\n    RUST_VERSION: ''"
        self.assert_reports(self.workflow(empty, head), "'$RUST_VERSION'")
        matrix = "- run: cargo build\n  env:\n    RUST_VERSION: ${{ matrix.rust }}"
        self.assert_reports(self.workflow(matrix, head), "not an exact version")

    def test_gap_5_alias_expansion_without_merge_keys_is_capped(self) -> None:
        bomb = "a0: &a0 [v]\n" + "".join(
            f"a{n}: &a{n} [{', '.join([f'*a{n - 1}'] * 10)}]\n" for n in range(1, 13))
        for text in (bomb, "a: &a [*a]\n"):
            with self.subTest(size=len(text)):
                self.write(".github/workflows/a.yml", text)
                (message,) = self.messages()
                self.assertIn("expand past", message)

    def test_gap_5_ordinary_heavy_reuse_stays_under_the_cap(self) -> None:
        jobs = "".join(f" j{n}:\n  <<: *job\n" for n in range(300))
        steps = "".join(f"  - run: echo {n}\n" for n in range(40))
        self.write(".github/workflows/a.yml",
                   f"jobs:\n base: &job\n  runs-on: x\n  steps:\n{steps}{jobs}")
        self.assertEqual(self.messages(), [])

    def test_gap_7_substitutions_installers_and_escapes(self) -> None:
        for script in (
            "rustup default `cat channel`",
            "rustup default (Get-Content channel)",
            "rustup toolchain install (Get-Content channel)",
            "curl https://sh.rustup.rs -sSf | sh -s -- -y",
            "rustup-init.exe -y",
            "rustup-init.exe -y # --default-toolchain none",
            "curl https://sh.rustup.rs | sh -s -- --default-toolchain stable",
            "rem x; rustup default stable",
            ":: || rustup default stable",
            "ru\\stup default stable",
            "rustup def\\ault stable",
            'echo "Step #1"; curl https://sh.rustup.rs -sSf | sh -s -- -y',
            "rustup default {stable,}",
        ):
            with self.subTest(script=script):
                self.assert_reports(self.run_step(script), "rustup: toolchain")
        pinned = "curl https://sh.rustup.rs | sh -s -- -y --default-toolchain "
        for name in ("1.99.1", "none"):
            self.assertEqual(self.run_step(pinned + name), [])

    def test_gap_7_shell_differences_do_not_hide_a_command(self) -> None:
        for script in (
            "true # see C:\\\nrustup default stable",
            "cd C:\\tools\\\nrustup default stable",
            "<# c #> rustup default stable",
            'echo "a\n#b"; rustup default stable',
            "#>; rustup default stable",
            "rustup default >log stable",
            "RUSTUP_TOOL\"\"CHAIN=stable cargo build",
            "rustup toolchain -v install stable",
            "rustup upgrade stable",
            "echo --default-toolchain none; curl https://sh.rustup.rs | sh",
        ):
            with self.subTest(script=script):
                self.assert_reports(self.run_step(script), "rustup: toolchain")
        head = 'env:\n RUST_VERSION: "1.99.1"\n'
        script = 'export RUST_VERSI""ON=stable\nrustup default "$RUST_VERSION"'
        self.assert_reports(self.run_step(script, head), "may only read")

    def test_gap_7_default_shells_and_expression_commands(self) -> None:
        shell = " run:\n  shell: rustup run beta bash {0}\n"
        for text in (f"defaults:\n{shell}jobs:\n x:\n  steps: []\n",
                     "jobs:\n x:\n  defaults:\n" + textwrap.indent(shell, "  ")):
            with self.subTest(text=text):
                self.write(".github/workflows/a.yml", text)
                self.assert_reports(self.messages(), "'beta'")
        self.assert_reports(self.workflow("- run: ${{ matrix.cmd }}"), "only an expression")
        env = "- run: cargo build\n  env: ${{ fromJSON(x) }}"
        self.assert_reports(self.workflow(env), "`env:` that is an expression")

    def test_gap_3_a_self_reference_is_refused_even_when_it_matches(self) -> None:
        step = ("- uses: adhithyan15/coding-adventures/.github/actions/rust-toolchain@main\n"
                '  with:\n    toolchain: "1.99.1"')
        self.assert_reports(self.workflow(step), "by its local path")

    def test_gap_7_xargs_comment_closers_and_word_escapes(self) -> None:
        for script in (
            "cat channel | xargs -I{} rustup default {}",
            "cat channel | xargs -I {} rustup default {}",
            'echo "a \\"\n#"; rustup default stable',
            "echo '\"' \"x\n#\"; rustup default stable",
            "echo a\\\n#; rustup default stable",
            "<#\n# end #>; rustup default stable",
            "ru`stup default stable",
            "ru^stup default stable",
        ):
            with self.subTest(script=script):
                self.assert_reports(self.run_step(script), "rustup: toolchain")

    def test_gap_4_a_default_shell_reads_rust_version(self) -> None:
        self.write(".github/workflows/a.yml", """
            env:
              RUST_VERSION: "1.99.1"
            defaults:
              run:
                shell: rustup run $RUST_VERSION bash {0}
            jobs:
              x:
                steps:
                  - run: echo "$A$B" >> "$GITHUB_ENV"
                  - run: ./build.sh
            """)
        self.assert_reports(self.messages(), "cannot be checked")

    def test_an_unreadable_action_is_a_finding(self) -> None:
        path = self.root / "action.yml"
        path.write_bytes(b"\xff\xfe")
        subprocess.run(["git", "add", "action.yml"], cwd=self.root, check=True)
        (message,) = self.messages()
        self.assertIn("cannot read this file", message)

    def test_gap_2_our_action_checked_out_into_a_subdirectory(self) -> None:
        uses = "./sub/.github/actions/rust-toolchain"
        self.assert_reports(self.workflow(self.action_step(uses)), "differs from rust")

    def test_gap_4_github_script_exports(self) -> None:
        step = ("- uses: actions/github-script@abc\n  with:\n"
                "    script: core.exportVariable('RUST_VERSION', 'stable')")
        self.assert_reports(self.workflow(step), "overrides the checked pin")

    def test_a_malformed_tag_is_a_finding_not_a_crash(self) -> None:
        for text in ("a: !!bool maybe\n", "a: !!timestamp nope\n",
                     'a: !!int ""\n', 'a: !!float ""\n'):
            with self.subTest(text=text):
                self.write(".github/workflows/a.yml", text)
                (message,) = self.messages()
                self.assertIn("cannot parse this workflow", message)

    def test_gap_7_a_program_looked_up_or_held_in_a_variable(self) -> None:
        for script in (
            "$(command -v rustup) default stable",
            '"$(which rustup)" default stable',
            "`which rustup` default stable",
            "& (Get-Command rustup).Source default stable",
            "$(command -v rustup) default 1.98.0",
            'R=rustup\n"$R" default stable',
            "${RUSTUP:-rustup} toolchain install beta",
        ):
            with self.subTest(script=script):
                self.assert_reports(self.run_step(script), "rustup: toolchain")

    def test_gap_7_runs_that_are_only_expressions(self) -> None:
        for step in ("- run: |\n    ${{ matrix.cmd }}",
                     "- run: >\n    ${{ matrix.a }} ${{ matrix.b }}"):
            with self.subTest(step=step):
                self.assert_reports(self.workflow(step), "only an expression")

    def test_gap_7_quoted_backticks_and_input_redirection(self) -> None:
        for script in ('rustup default "`cat channel`"',
                       "rustup </dev/null default 1.98.0",
                       "rustup 0< in default 1.98.0"):
            with self.subTest(script=script):
                self.assert_reports(self.run_step(script), "rustup: toolchain")

    def test_gap_7_rust_version_must_suit_the_shell(self) -> None:
        head = 'env:\n RUST_VERSION: "1.99.1"\n'
        sh, ps = 'rustup default "$RUST_VERSION"', "rustup default $env:RUST_VERSION"
        for script, shell in ((sh, "bash"), (sh, "bash -e {0}"), (ps, "pwsh"),
                              ("rustup default %RUST_VERSION%", "cmd"),
                              ("rustup default ${{ env.RUST_VERSION }}", "python")):
            with self.subTest(script=script, shell=shell):
                self.assertEqual(self.run_step(script, head, shell), [])
        for script, shell in ((sh, "pwsh"), (ps, "bash"), (sh, "cmd")):
            with self.subTest(script=script, shell=shell):
                self.assert_reports(self.run_step(script, head, shell), "rustup: toolchain")
        for runner, passes in (("ubuntu-latest", True), ("windows-latest", False),
                               ("${{ matrix.os }}", False)):
            with self.subTest(runner=runner):
                self.write(".github/workflows/a.yml",
                           f"{head}jobs:\n x:\n  runs-on: {runner}\n"
                           f"  steps:\n   - run: {sh}\n")
                self.assertEqual(self.messages() == [], passes)

    def test_gap_4_a_reader_split_over_lines_and_a_composite_writer(self) -> None:
        head = 'env:\n RUST_VERSION: "1.99.1"\n'
        steps = ('- run: echo "$A$B" >> "$GITHUB_ENV"\n'
                 '- run: |\n    TC=$RUST_VER\\\n    SION ./build.sh')
        self.assert_reports(self.workflow(steps, head), "cannot be checked")
        self.write("action.yml", "runs:\n  steps:\n"
                   '    - run: echo RUST_VERSION=1.98.0 >> "$GITHUB_ENV"\n')
        self.assert_reports(self.messages(), "action.yml:3: writing RUST_VERSION")

    def test_only_the_rust_action_may_install_its_input(self) -> None:
        text = 'runs:\n  steps:\n    - run: rustup default "$TOOLCHAIN"\n      shell: bash\n'
        self.write(".github/actions/rust-toolchain/action.yml", text)
        self.assertEqual(self.messages(), [])
        self.write("action.yml", text)
        self.assert_reports(self.messages(), "action.yml:3: rustup: toolchain '$TOOLCHAIN'")

    def test_gap_5_long_text_counts_toward_the_cap(self) -> None:
        script = "x" * 30_000
        for copies, refused in ((100, False), (1000, True)):
            with self.subTest(copies=copies):
                aliases = "".join("  - *s\n" for _ in range(copies))
                self.write(".github/workflows/a.yml",
                           f"jobs:\n x:\n  steps:\n  - &s\n    run: {script}\n{aliases}")
                self.assertEqual(any("expand past" in m for m in self.messages()), refused)

    def test_gap_4_powershell_compound_and_multiple_assignment(self) -> None:
        head = 'env:\n RUST_VERSION: "1.99.1"\n'
        for script in (
            '$env:RUSTUP_TOOLCHAIN += "stable"',
            '$env:RUST_VERSION += "-x"',
            '$env:RUST_VERSION, $y = "stable", 1',
            '$y, $env:RUSTUP_TOOLCHAIN = 1, "stable"',
        ):
            with self.subTest(script=script):
                self.assert_reports(self.run_step(script, head, "pwsh"), "may only read")

    def test_gap_4_a_look_alike_action_and_an_aliased_env_file(self) -> None:
        head = 'env:\n RUST_VERSION: "1.99.1"\n'
        steps = ("- uses: ./x/.github/actions/rust-toolchain\n  with:\n"
                 '    toolchain: "1.99.1"\n'
                 f"- uses: {pins.RUST_ACTION}\n  with:\n"
                 "    toolchain: ${{ env.RUST_VERSION }}")
        self.assert_reports(self.workflow(steps, head), "cannot be checked")
        alias = 'env:\n F: ${{ github.env }}\n'
        self.assert_reports(self.run_step('echo "$L" >> "$F"', alias), "under another name")

    def test_gap_7_start_process_argument_lists(self) -> None:
        for script in ("Start-Process rustup -ArgumentList default,stable -Wait",
                       "Start-Process rustup -ArgumentList 'default','1.98.0'"):
            with self.subTest(script=script):
                self.assert_reports(self.run_step(script, shell="pwsh"), "rustup: toolchain")

    def test_composite_actions_anywhere_and_unparseable_ones(self) -> None:
        for rel in ("action.yml", "tools/x/action.yaml"):
            with self.subTest(rel=rel):
                self.write(rel, "runs:\n  steps:\n    - run: rustup default stable\n")
                self.assertTrue(any(m.startswith(rel + ":3:") for m in self.messages()))
                self.write(rel, "runs: [\n")
                self.assertTrue(any("cannot parse" in m for m in self.messages()))
                self.write(rel, "name: fine\n")

    def test_an_inline_version_may_be_a_reasoned_deviation(self) -> None:
        deviation = {"file": ".github/workflows/a.yml", "input": "rustup",
                     "value": "1.98.0", "reason": "deliberately old"}
        self.write_pins(dict(PINS, deviations=[deviation]))
        self.assertEqual(self.run_step("rustup default 1.98.0"), [])


class RepositoryTests(unittest.TestCase):
    def test_the_repository_itself_is_pinned(self) -> None:
        findings = pins.check(pins.REPO_ROOT)
        self.assertEqual([str(f) for f in findings], [])

    def test_main_reports_success_and_failure(self) -> None:
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(pins.main(["check"]), 0)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            (root / "mise.toml").write_text('[tools]\ngo = "latest"\n', encoding="utf-8")
            data = root / "code/specs/data"
            data.mkdir(parents=True)
            (data / "toolchain-pins.json").write_text(json.dumps(PINS), encoding="utf-8")
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(pins.main(["check", "--root", str(root)]), 1)


if __name__ == "__main__":
    unittest.main()
