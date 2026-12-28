"""Which `run:` scripts are the publishers and the re-run check."""

import pytest
from coding_adventures_test_bootstrap.fuzz import fuzz_text

from coding_adventures_github_actions_simulator.recognise import (
    command_hash,
    inline_publisher,
    is_rerun_check,
    looks_like_publisher,
    script_publisher,
)

TOKEN = {"GH_TOKEN": "${{ secrets.GITHUB_TOKEN }}"}
COMMAND = (
    "python3 -I code/scripts/deploy_gh_pages.py"
    ' --publish-dir "$FROM" --destination-dir "$TO"'
)
ENV = {**TOKEN, "FROM": "site", "TO": "a/b"}
MESSAGE = 'echo "::error::${RUN_SHA} is not ${tip}"'
ORIGIN = f"""set -euo pipefail
tip="$(git ls-remote origin refs/heads/main | cut -f1)"
if [ "$tip" != "$RUN_SHA" ]; then
  {MESSAGE}
  exit 1
fi
"""
URL = ORIGIN.replace(
    'tip="$(git ls-remote origin refs/heads/main | cut -f1)"',
    """# a comment is not a command
auth="AUTHORIZATION: basic $(printf 'x-access-token:%s' "$GH_TOKEN" | base64 -w0)"
tip="$(GIT_TERMINAL_PROMPT=0 GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0="http.$SERVER_URL/.extraheader" GIT_CONFIG_VALUE_0="$auth" \\
  git ls-remote "$REMOTE_URL" refs/heads/main | cut -f1)\"""",  # noqa: E501
)
ORIGIN_ENV = {"RUN_SHA": "${{ github.sha }}"}
URL_ENV = {
    **ORIGIN_ENV,
    "GH_TOKEN": "${{ github.token }}",
    "REMOTE_URL": "${{ github.server_url }}/${{ github.repository }}.git",
    "SERVER_URL": "${{ github.server_url }}",
}


def test_the_script_command_is_read_with_its_environment():
    spec = script_publisher(COMMAND, ENV)
    assert (spec.variant, spec.publish_dir, spec.destination) == (
        "script",
        "site",
        "a/b",
    )
    wrapped = COMMAND.replace(" --publish-dir", " \\\n  --publish-dir")
    assert script_publisher(wrapped, ENV) == spec


@pytest.mark.parametrize(
    ("command", "env"),
    [
        (COMMAND + " || true", ENV),
        (COMMAND + "\necho done", ENV),
        (COMMAND + " --remote x", ENV),
        (COMMAND, {**ENV, "GH_TOKEN": "${{ secrets.OTHER }}"}),
        (COMMAND, {**ENV, "FROM": "${{ vars.X }}"}),
        (COMMAND, {**ENV, "FROM": ""}),
        (COMMAND, {**ENV, "TO": ".."}),
        (COMMAND, {**ENV, "TO": "a/.git"}),
        (COMMAND, {**ENV, "TO": ""}),
    ],
)
def test_anything_else_is_not_the_publisher(command, env):
    assert script_publisher(command, env) is None
    assert looks_like_publisher(command)


def test_the_inline_publisher_is_pinned_by_its_commands():
    script = "# why\ngit push origin HEAD:gh-pages\n"
    pinned = command_hash("git push origin HEAD:gh-pages")
    env = {**TOKEN, "DESTINATION_DIR": "app"}
    assert inline_publisher(script, env, pinned).destination == "app"
    assert inline_publisher(script, env) is None
    assert inline_publisher(script + "true", env, pinned) is None
    for wrong in (
        {**env, "EXTRA": "x"},
        {**env, "DESTINATION_DIR": "../x"},
        {**env, "GH_TOKEN": "x"},
    ):
        assert inline_publisher(script, wrong, pinned) is None


@pytest.mark.parametrize(("script", "env"), [(ORIGIN, ORIGIN_ENV), (URL, URL_ENV)])
def test_both_forms_of_the_rerun_check(script, env):
    assert is_rerun_check(script, env)


@pytest.mark.parametrize(
    ("old", "new"),
    [
        ("exit 1", "exit 0"),
        ('!= "$RUN_SHA"', '== "$RUN_SHA"'),
        ("refs/heads/main", "refs/heads/dev"),
        (MESSAGE, 'echo "$(curl x)"'),
        ("set -euo pipefail", "set -u"),
        ("fi\n", "fi || true\n"),
    ],
)
def test_a_weakened_check_is_not_recognised(old, new):
    assert old in ORIGIN
    assert not is_rerun_check(ORIGIN.replace(old, new), ORIGIN_ENV)


def test_the_check_needs_the_commit_it_compares():
    assert not is_rerun_check(ORIGIN, {"RUN_SHA": "${{ github.ref }}"})


def test_fuzz_the_recognisers():
    def target(text):
        script_publisher(text, ENV)
        inline_publisher(text, TOKEN)
        is_rerun_check(text, ORIGIN_ENV)
        looks_like_publisher(text)

    report = fuzz_text(
        target,
        seed=2026,
        iterations=3000,
        max_input_bytes=1200,
        initial_corpus=[ORIGIN, URL, COMMAND],
    )
    assert report.is_clean, report
