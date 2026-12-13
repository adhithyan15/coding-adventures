"""NN59-only LOCAL command/inventory admission, not producer qualification.

The injected executor is a caller capability and can lie. Matching records
cannot authenticate source execution or qualify unrelated supplied payloads.
This unit has no I/O and no public/export/evidence-E success state.
"""

import hashlib
import re

from .lifecycle import ContractError, compact_bytes, parse_json_bytes
from .release_descriptor import CAPS

TEST_PATH = "code/programs/python/scalar-affine-vm-experiment/tests/test_public_cli.py"
TEST_PREFIX = "test_public_cli.PublicLifecycleCliTests."
TESTS = tuple(
    TEST_PREFIX + name
    for name in (
        "test_train_resume_and_offline_inference_match_independent_oracles",
        "test_wrong_vm_target_mutant_fails_the_independent_state_oracle",
        "test_wrong_vm_update_mutant_fails_independent_fraction_state_oracle",
    )
)
COMMAND_KEYS = (
    "command_id",
    "tool_id",
    "argv",
    "cwd_id",
    "returncode",
    "selected_tests",
    "executed_tests",
    "stdout_sha256",
    "stderr_sha256",
    "observations_sha256",
)


def _need(condition, message):
    if not condition:
        raise ContractError("local command admission: " + message)


def _record(value, keys):
    _need(type(value) is dict and len(value) == len(keys), "record type/count")
    _need(tuple(value) == keys, "unknown/missing/unordered fields")
    return value


def _parse(raw, limit=65536):
    _need(type(raw) is bytes and 0 < len(raw) <= limit, "JSON byte/type cap")
    value = parse_json_bytes(raw, limit)
    _need(compact_bytes(value) == raw, "noncanonical JSON")
    return value


def _digest(raw):
    return hashlib.sha256(raw).hexdigest()


def _hash(value):
    _need(type(value) is str and re.fullmatch(r"[0-9a-f]{64}", value) is not None, "invalid digest")


def _sources(rows):
    _need(type(rows) is list and 1 <= len(rows) <= 16, "source count/type")
    last = ""
    for row in rows:
        _record(row, ("path", "sha256"))
        path = row["path"]
        _need(
            type(path) is str
            and len(path) <= 128
            and re.fullmatch(r"[A-Za-z0-9_./-]+", path) is not None
            and path > last
            and all(p not in ("", ".", "..") for p in path.split("/")),
            "invalid source path/order",
        )
        _hash(row["sha256"])
        last = path


def _tool(tool):
    _record(tool, ("name", "version", "abi", "platform", "sha256"))
    _need(tool["name"] == "python", "tool must be python")
    for key in ("version", "abi", "platform"):
        value = tool[key]
        _need(type(value) is str and value.isascii() and 0 < len(value) <= 64, "tool text/type cap")
    _hash(tool["sha256"])


def _origins(rows, expected):
    _need(type(rows) is list and len(rows) == len(expected), "test origin cardinality")
    for row in rows:
        _record(row, ("test_id", "path", "sha256"))
    _need(rows == expected, "redirected test origins")


def _inventory(payloads):
    _need(type(payloads) is dict and len(payloads) == 10, "exact ten payloads required")
    _need(set(payloads) == set(CAPS), "payload names differ")
    for name, cap in CAPS.items():
        _need(type(payloads[name]) is bytes and 0 < len(payloads[name]) <= cap, "payload byte/type cap")
    _need(sum(len(raw) for raw in payloads.values()) <= 102400, "payload aggregate cap")
    return [{"name": n, "bytes": len(payloads[n]), "sha256": _digest(payloads[n])} for n in sorted(CAPS)]


def run_local_command_check(plan_raw, payloads, *, execute):
    """Admit one expected NN59 check and mechanical inventory, LOCAL only."""
    plan = _record(_parse(plan_raw), ("format", "mode", "source_revision", "source_files", "tool", "command", "payloads"))
    _need(plan["format"] == "NN59-local-command-plan-v1" and plan["mode"] == "LOCAL_DEVELOPMENT", "unsupported mode/format")
    revision = plan["source_revision"]
    _need(type(revision) is str and re.fullmatch(r"[0-9a-f]{40}", revision) is not None and revision != "0" * 40, "zero/invalid source revision")
    _sources(plan["source_files"])
    _tool(plan["tool"])
    command = _record(plan["command"], ("command_id", "argv", "cwd_id", "selected_tests", "test_origins"))
    _need(command["command_id"] == "nn59-public-cli-qualification" and command["cwd_id"] == "nn59-tests", "unsupported command/cwd")
    selected = command["selected_tests"]
    _need(type(selected) is list and 1 <= len(selected) <= 3 and all(type(t) is str and t in TESTS for t in selected), "selected test identities")
    _need(selected == sorted(set(selected)) and command["argv"] == ["-m", "unittest", "-v", *selected], "argv/test selection differs")
    sources = {row["path"]: row["sha256"] for row in plan["source_files"]}
    _need(TEST_PATH in sources, "missing selected test source")
    origins = [{"test_id": t, "path": TEST_PATH, "sha256": sources[TEST_PATH]} for t in selected]
    _origins(command["test_origins"], origins)
    expected_files = _inventory(payloads)
    rows = plan["payloads"]
    _need(type(rows) is list and len(rows) == 10, "inventory cardinality")
    for row, expected in zip(rows, expected_files, strict=True):
        _record(row, ("name", "bytes", "sha256"))
        _need(type(row["bytes"]) is int and row == expected, "payload inventory mismatch")
    _need(callable(execute), "executor capability required")
    result = execute(compact_bytes(command))
    _need(type(result) is tuple and len(result) == 4, "executor result shape")
    observation_raw, stdout, stderr, events_raw = result
    for value, cap in ((observation_raw, 65536), (stdout, 262144), (stderr, 262144), (events_raw, 1048576)):
        _need(type(value) is bytes and len(value) <= cap, "executor output byte/type cap")
    observation = _record(_parse(observation_raw), ("format", "source_revision", "source_files", "tool", "test_origins", "command"))
    events = _record(_parse(events_raw, 1048576), ("format", "collected_tests", "tests"))
    _need(events["format"] == "NN59-local-test-events-v1", "event format")
    tests = events["tests"]
    _need(type(tests) is list and len(tests) > 0, "zero tests observed")
    _need(len(tests) == len(selected) and events["collected_tests"] == selected, "collected/executed test count/identity")
    for row, name in zip(tests, selected, strict=True):
        _record(row, ("id", "outcome"))
        _need(row["id"] == name and row["outcome"] == "pass", "failed or redirected test")
    _need(observation["format"] == "NN59-command-observation-v1", "observation format")
    _sources(observation["source_files"])
    _tool(observation["tool"])
    _origins(observation["test_origins"], origins)
    _need(observation["source_revision"] == revision and observation["source_files"] == plan["source_files"], "observed source mismatch")
    _need(observation["tool"] == plan["tool"], "observed tool mismatch")
    actual = _record(observation["command"], COMMAND_KEYS)
    _need(actual["command_id"] == command["command_id"] and actual["tool_id"] == plan["tool"]["name"], "observed command/tool identity")
    _need(actual["argv"] == command["argv"] and actual["cwd_id"] == command["cwd_id"], "observed argv/cwd mismatch")
    _need(type(actual["returncode"]) is int and actual["returncode"] == 0, "failed/noninteger exit status")
    _need(actual["selected_tests"] == selected and actual["executed_tests"] == selected, "observed test IDs mismatch")
    _need(
        actual["stdout_sha256"] == _digest(stdout) and actual["stderr_sha256"] == _digest(stderr) and actual["observations_sha256"] == _digest(events_raw),
        "raw output/observation digest mismatch",
    )
    return compact_bytes(
        {
            "format": "NN59-local-command-admission-v1",
            "status": "LOCAL_DEVELOPMENT",
            "publishable": False,
            "producer_qualified": False,
            "descriptor_admitted": False,
            "evidence_commit": None,
            "source_revision": revision,
            "command_id": command["command_id"],
            "payloads": expected_files,
        }
    )
