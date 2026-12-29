"""NN59-only LOCAL command/inventory admission, not producer qualification.

The injected executor is a caller capability and can lie. Matching records
cannot authenticate source execution or qualify unrelated supplied payloads.
This unit has no I/O and no public/export/evidence-E success state.
"""

import hashlib
import json
import re

from .lifecycle import ContractError, _keys, compact_bytes, parse_json_bytes
from .release_descriptor import CAPS


def _validate_installed_context_fields(context, platform):
    platform_value = context.get("platform")
    platform_prefix = platform + "-"
    if (
        type(platform_value) is not str
        or not platform_value.isascii()
        or not len(platform_prefix) < len(platform_value) <= 64
        or not platform_value.startswith(platform_prefix)
    ):
        raise ValueError("installed full-run context platform mismatch")
    packages = context.get("packages")
    if type(packages) is not list or not 1 <= len(packages) <= 8:
        raise ValueError("installed full-run context packages must be a list of 1 to 8 entries")
    for index, package in enumerate(packages):
        _keys(package, ("name", "version"), f"installed full-run context packages[{index}]")
    for package in packages:
        version = package["version"]
        if type(version) is not str or not version.isascii() or len(version.encode()) > 32:
            raise ContractError("invalid package version")
    for package in packages:
        name = package["name"]
        if type(name) is not str or not name or not name.isascii() or len(name.encode()) > 48:
            raise ContractError("invalid package name")
    previous_name = None
    for package in packages:
        name = package["name"]
        if previous_name is not None and name <= previous_name:
            raise ContractError("packages must be sorted by unique name")
        previous_name = name


def _parse_installed_provider_context(raw, expected_run_id, label):
    if type(raw) is not str:
        raise ValueError(f"{label} context provider must return text")
    if len(raw) > 4096:
        raise ValueError("installed context exceeds 4096-byte context limit")
    encoded = raw.encode("utf-8")
    if len(encoded) > 4096:
        raise ValueError("installed context exceeds 4096-byte context limit")
    document = json.loads(raw)
    if type(document) is not dict:
        raise ValueError(f"{label} context must be a JSON object")
    if raw != compact_bytes(document).decode("utf-8"):
        raise ValueError(f"{label} context must use canonical compact JSON")
    if document.get("run_id") != expected_run_id:
        raise ValueError(f"{label} context run_id mismatch")
    return document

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


def _sources(rows, maximum=16):
    _need(type(rows) is list and 1 <= len(rows) <= maximum, "source count/type")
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
    _origin_records(rows)
    _need(rows == expected, "redirected test origins")


def _origin_records(rows):
    for row in rows:
        _record(row, ("test_id", "path", "sha256"))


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


# The second unit validates one fixed experiment's observed transitions. It
# neither advances a VM nor manufactures its output: the exclusive collaborator
# returns the bytes actually read by its application-side controller. That
# controller remains trusted; these comparisons are not execution attestation.
OUTPUT_IDS = ("full", "checkpoint", "prefix", "resume", "infer")
TRACE_CARDINALITIES = (
    ("full", 400, 4, 10),
    ("checkpoint", 0, 0, 0),
    ("prefix", 137, 0, 0),
    ("resume", 263, 4, 10),
    ("infer", 0, 1, 2),
)
INSTRUMENT_PATH = "code/programs/python/scalar-affine-vm-experiment/tests/instrumented_cli.py"
CONTROLLER_PATH = "code/programs/python/scalar-affine-vm-experiment/tests/test_producer_output_binding.py"
OUTPUT_PLAN_KEYS = ("format", "mode", "source_revision", "source_files", "tool", "context", "inputs", "test_origins", "commands")
OUTPUT_COMMAND_KEYS = ("command_id", "argv", "cwd_id", "returncode", "stdout", "stderr", "steps", "compilations", "forwards")


def _output_byte_bound(raw, cap):
    _need(type(raw) is bytes and 0 < len(raw) <= cap, "output JSON byte/type cap")


def _output_parse(raw, cap):
    """Bound this selected CLI capsule without widening lifecycle JSON limits."""
    import json

    from .lifecycle import _float_token, _int_token, _reject_constant, _unique_object

    _output_byte_bound(raw, cap)
    try:
        text = raw.decode("utf-8", errors="strict")
        depth = 0
        string = escaped = False
        for char in text:
            if string:
                if escaped:
                    escaped = False
                elif char == "\\":
                    escaped = True
                elif char == '"':
                    string = False
            elif char == '"':
                string = True
            elif char in "[{":
                depth += 1
                _need(depth <= 8, "output JSON nesting cap")
            elif char in "]}":
                depth -= 1
                _need(depth >= 0, "output JSON nesting")
        _need(depth == 0 and not string, "output JSON structure")
        value = json.loads(text, object_pairs_hook=_unique_object, parse_float=_float_token, parse_int=_int_token, parse_constant=_reject_constant)

        def shape(item, level=1):
            _need(level <= 8, "output JSON shape depth")
            if type(item) is str:
                _need(len(item.encode("utf-8")) <= 4096, "output JSON string cap")
            elif type(item) is list:
                for child in item:
                    shape(child, level + 1)
            elif type(item) is dict:
                _need(len(item) <= 32 and all(len(k.encode()) <= 128 for k in item), "output JSON object cap")
                for child in item.values():
                    shape(child, level + 1)

        shape(value)
        _need(compact_bytes(value) == raw, "output noncanonical JSON")
        return value
    except (UnicodeError, ValueError, RecursionError) as exc:
        raise ContractError("output JSON: " + str(exc)) from exc


def _output_commands(rows, context):
    _need(type(rows) is list and len(rows) == 5, "five lifecycle commands required")
    for row, name in zip(rows, OUTPUT_IDS, strict=True):
        _record(row, ("command_id", "argv", "cwd_id"))
        _need(row["command_id"] == name and row["cwd_id"] == "nn59-root", "lifecycle command/cwd")
        argv = row["argv"]
        _need(type(argv) is list and 1 <= len(argv) <= 32, "lifecycle argv count")
        _need(all(type(v) is str and 0 < len(v.encode("utf-8")) <= 4096 for v in argv), "lifecycle argv token")
        _need(len(compact_bytes(row)) <= 8192, "lifecycle command cap")

    _need(len(rows[0]["argv"]) == 5, "fixed full command profile")
    root = rows[0]["argv"][2]
    for row, run_id in zip(rows[:3], ("full-run", "checkpoint-137", "prefix-137"), strict=True):
        argv = ["train", "--run-root", root, "--context-json", compact_bytes(dict(context, run_id=run_id)).decode()]
        if run_id != "full-run":
            argv += ["--checkpoint-at", "137"]
        _need(row["argv"] == argv, "fixed train command profile")
    _need(
        rows[3]["argv"]
        == ["resume", "--run-root", root, "--source-run-id", "checkpoint-137", "--context-json", compact_bytes(dict(context, run_id="resumed-run")).decode()],
        "fixed resume command profile",
    )
    argv = rows[4]["argv"]
    _need(
        len(argv) == 9
        and argv[::2] == ["infer", argv[2], argv[4], argv[6], "<inventory-sha256>"]
        and argv[1::2] == ["--bundle-root", "--input-file", "--output-root", "--expected-inventory-sha256"],
        "fixed infer command profile",
    )


def _output_context_sources(context_rows, sources):
    _need(type(context_rows) is list, "planned context sources")
    _need(type(sources) is dict, "planned context sources")
    for row in context_rows:
        _record(row, ("path", "sha256"))
        path = row["path"]
        digest = row["sha256"]
        _need(type(path) is str and type(digest) is str, "planned context sources")
        _need(sources.get(path) == digest, "planned context sources")


def _output_test_roles(installed):
    return [
        *[(test, TEST_PATH) for test in (TESTS if installed else TESTS[:1])],
        ("nn59-instrumented-cli", INSTRUMENT_PATH),
        ("nn59-local-output-controller", CONTROLLER_PATH),
    ]


def _output_context(plan, installed=False):
    from .lifecycle import validate_context

    context = validate_context(compact_bytes(plan["context"]))
    _need(context["source_revision"] == plan["source_revision"], "planned context revision")
    _need(context["run_id"] == "full-run" and context["runtime"] == "Python " + plan["tool"]["version"], "planned context runtime/run")
    sources = {r["path"]: r["sha256"] for r in plan["source_files"]}
    _output_context_sources(context["source_files"], sources)
    expected = [
        {"test_id": test, "path": path, "sha256": sources.get(path)}
        for test, path in _output_test_roles(installed)
    ]
    _need(all(r["sha256"] is not None for r in expected), "missing output test sources")
    _origins(plan["test_origins"], expected)
    return context


def _near(actual, expected, label):
    import math

    _need(type(actual) is float and math.isfinite(actual) and math.isfinite(expected) and math.isclose(actual, expected, rel_tol=0.0, abs_tol=1e-12), label)


def _output_steps(rows, start, stop, sequence, initial, label):
    from .lifecycle import TRAIN_ROWS

    _need(type(rows) is list and len(rows) == stop - start, label + " call count")
    previous = initial
    for index, row in enumerate(rows, start):
        _record(
            row,
            (
                "sequence_id",
                "sample_index",
                "x",
                "target",
                "prediction",
                "loss",
                "before_next_sample_index",
                "before_parameters",
                "after_next_sample_index",
                "after_parameters",
            ),
        )
        _, x, target = TRAIN_ROWS[index % 4]
        _need(type(row["sample_index"]) is int and row["sample_index"] == index and row["sequence_id"] == sequence, label + " cursor/sequence")
        _need(
            type(row["before_next_sample_index"]) is int
            and row["before_next_sample_index"] == index
            and type(row["after_next_sample_index"]) is int
            and row["after_next_sample_index"] == index + 1,
            label + " transition cursor",
        )
        _need(type(row["x"]) is float and row["x"] == x and type(row["target"]) is float and row["target"] == target, label + " input/target")
        for key in ("before_parameters", "after_parameters"):
            _need(type(row[key]) is dict and set(row[key]) == {"weight", "bias"}, label + " parameter keys")
        before, after = row["before_parameters"], row["after_parameters"]
        for key in ("weight", "bias"):
            _near(before[key], previous[key], label + " before_parameters." + key)
        prediction = before["weight"] * x + before["bias"]
        residual = prediction - target
        _near(row["prediction"], prediction, label + " prediction")
        _near(row["loss"], residual * residual, label + " loss")
        _near(after["weight"], before["weight"] - 0.01 * 2 * residual * x, label + " after_parameters.weight")
        _near(after["bias"], before["bias"] - 0.01 * 2 * residual, label + " after_parameters.bias")
        previous = after
    return previous


def _output_run(files, context, inputs):
    from .lifecycle import DATASET_ID, EXECUTOR_ID, GENERATOR_ID, RunInputs, TrainingRun, compact_bytes
    from .release_descriptor import _crosslinks, _files

    inventory = _files(files)
    _crosslinks(files, context["source_revision"], context["run_id"])
    receipt = parse_json_bytes(files["run_receipt.json"], 32768)
    _need(receipt["context"] == context, "captured context differs from plan")
    _need(receipt["dataset_id"] == DATASET_ID and receipt["generator_id"] == GENERATOR_ID, "receipt dataset/generator identity")
    actual_inputs = [{"name": n, "bytes": len(files[n]), "sha256": _digest(files[n])} for n in sorted(("dataset.jsonl", "run-config.json", "graph.json"))]
    _need(actual_inputs == inputs, "captured input bytes differ from plan")
    run = TrainingRun(RunInputs(files["dataset.jsonl"], files["run-config.json"], files["graph.json"], compact_bytes(context)), files["resume-checkpoint.json"])
    _need(
        run.state.next_sample_index == 400
        and files["vm-state.json"] == parse_json_bytes(files["resume-checkpoint.json"], 32768)["state_snapshot_utf8"].encode(),
        "final checkpoint/state binding",
    )
    _need(files["instruction-trace.json"] == run.trace_raw, "compiled instruction trace")
    sources = {r["path"]: r["sha256"] for r in context["source_files"]}
    _need(
        receipt["model_id"] == run.module.model_id
        and receipt["sequence_id"] == run.sequence_id
        and receipt["parameter_ids"] == [b.parameter_id for b in run.module.parameter_bindings],
        "receipt model/sequence",
    )
    _need(
        receipt["vm_executor_id"] == EXECUTOR_ID
        and receipt["vm_executor_source_sha256"] == sources["code/packages/python/neural-graph-vm/src/neural_graph_vm/__init__.py"]
        and receipt["generator_source_sha256"] == sources["code/datasets/scalar-threshold-v1/generate.py"],
        "receipt source/executor",
    )
    _need(
        all(type(receipt[k]) is int and receipt[k] == v for k, v in (("epochs", 100), ("training_steps", 400), ("next_step", 400), ("instruction_count", 18)))
        and receipt["schedule_version"] == "train-order-v1",
        "receipt schedule",
    )
    return run, receipt, inventory


def _observed_equal(actual, expected, label):
    """Compare a closed metric/checkpoint projection, preserving scalar types."""
    if type(expected) is float:
        _near(actual, expected, label)
    elif type(expected) is dict:
        _need(type(actual) is dict and tuple(actual) == tuple(expected), label + " fields")
        for key in expected:
            _observed_equal(actual[key], expected[key], label + "." + key)
    else:
        _need(type(actual) is type(expected) and actual == expected, label)


def _output_metrics(run, receipt, rows):
    from .lifecycle import TEST_ROWS, TRAIN_ROWS, VALIDATION_ROWS, _baseline, _metrics, _scores

    _need(type(receipt["training_curve"]) is list and len(receipt["training_curve"]) == 100, "observed online metrics count")
    for epoch, record in enumerate(receipt["training_curve"], 1):
        _record(record, ("epoch", "pre_update_metrics"))
        _need(type(record["epoch"]) is int and record["epoch"] == epoch, "observed online epoch")
        scores = [row["prediction"] for row in rows[(epoch - 1) * 4 : epoch * 4]]
        _observed_equal(record["pre_update_metrics"], _metrics(list(TRAIN_ROWS), scores), "observed online metrics")
    _, baseline = _baseline(list(TRAIN_ROWS))
    _observed_equal(receipt["baseline"], baseline, "frozen baseline")
    for key, partition in (("train_metrics", TRAIN_ROWS), ("validation_metrics", VALIDATION_ROWS), ("test_metrics", TEST_ROWS)):
        _observed_equal(receipt[key], _metrics(list(partition), _scores(run.module, run.state, list(partition))), "frozen metrics " + key)


def _output_checkpoint_metrics(run, rows, label):
    # Checkpoint prefix losses/counts are accumulated observations, not a second
    # way to train. The arithmetic of every observed prediction was checked first.
    def record(samples, epoch):
        counts = {"true_negative": 0, "false_positive": 0, "false_negative": 0, "true_positive": 0}
        for row in samples:
            prediction = 1 if row["prediction"] >= 0 else -1
            key = (
                "true_negative"
                if row["target"] == -1 and prediction == -1
                else "false_positive"
                if row["target"] == -1
                else "false_negative"
                if prediction == -1
                else "true_positive"
            )
            counts[key] += 1
        return {"epoch": epoch, "squared_error_sum": sum(row["loss"] for row in samples), **counts}

    for epoch, actual in enumerate(run.prefix, 1):
        _observed_equal(actual, record(rows[(epoch - 1) * 4 : epoch * 4], epoch), label + " prefix metrics")
    if run.partial is not None:
        start = len(run.prefix) * 4
        expected = record(rows[start:], len(run.prefix) + 1)
        expected = {"epoch": expected["epoch"], "sample_count": len(rows) - start, **{k: v for k, v in expected.items() if k != "epoch"}}
        _observed_equal(run.partial, expected, label + " partial metrics")


def _projection_weight(value, label):
    """JSON1 and1.0 can name one weight; true cannot.

    Python deliberately makes bool a subtype of int. Checking exact numeric
    token kinds before equality preserves JSON's separate boolean domain without
    imposing a float-only encoding on the fixed unit edge.
    """
    import math

    _need(type(value) in (int, float) and math.isfinite(value), label + " numeric weight")


INSTALLED_KEYS = ("format", "executable", "cwd", "site_root", "instrumenter", "log_root", "input_files", "artifact_manifest_sha256", "qualification_sha256")
INSTALLED_ID_KEYS = ("command_id", "test_id", "purpose", "argv", "cwd", "env")
INSTALLED_OBS_KEYS = (*INSTALLED_ID_KEYS, "returncode", "stdout", "stderr", "steps", "compilations", "forwards", "module_origins")
INSTALLED_PURPOSES = ("train-full-run", "train-checkpoint-137", "train-prefix-137", "resume-resumed-run", "infer-exact-asset-infer")
INSTALLED_MODULES = (
    ("multi_directed_graph", "code/packages/python/multi-directed-graph/src/", "multi_directed_graph/__init__.py"),
    ("multi_directed_graph.multi_directed_graph", "code/packages/python/multi-directed-graph/src/", "multi_directed_graph/multi_directed_graph.py"),
    ("neural_graph_vm", "code/packages/python/neural-graph-vm/src/", "neural_graph_vm/__init__.py"),
    ("neural_network", "code/packages/python/neural-network/src/", "neural_network/__init__.py"),
    ("scalar_affine_vm_experiment", "code/programs/python/scalar-affine-vm-experiment/src/", "scalar_affine_vm_experiment/__init__.py"),
    ("scalar_affine_vm_experiment.cli", "code/programs/python/scalar-affine-vm-experiment/src/", "scalar_affine_vm_experiment/cli.py"),
    ("scalar_affine_vm_experiment.lifecycle", "code/programs/python/scalar-affine-vm-experiment/src/", "scalar_affine_vm_experiment/lifecycle.py"),
)


def _installed_path(value):
    # Paths are bounded identity data, never a filesystem service in this core.
    _need(type(value) is str and 0 < len(value.encode()) <= 4096 and value.startswith("/")
          and "\\" not in value and all(p not in ("", ".", "..") for p in value[1:].split("/")), "installed absolute path")


def _installed_paths(binding):
    for key in ("executable", "cwd", "site_root", "instrumenter", "log_root"):
        _installed_path(binding[key])


def _installed_inputs(binding):
    inputs = binding["input_files"]
    _need(type(inputs) is list and len(inputs) == 3, "installed input bindings")
    for row, name in zip(inputs, ("dataset.jsonl", "graph.json", "run-config.json"), strict=True):
        _record(row, ("name", "path"))
        _need(row["name"] == name, "installed input binding name/order")
        _installed_path(row["path"])
    return inputs


def _installed_refs(binding):
    for key in ("artifact_manifest_sha256", "qualification_sha256"):
        _hash(binding[key])
        _need(binding[key] != "0" * 64, "installed external reference")


def _installed_argv(argv):
    _need(type(argv) is list and 0 < len(argv) <= 32 and all(type(t) is str and 0 < len(t.encode()) <= 4096 for t in argv), "installed argv bounds")


def _installed_command_identity_bound(row):
    _need(len(compact_bytes(row)) <= 8192, "installed command identity cap")


def _installed_run_root(binding):
    return binding["log_root"] + "/runs"


def _installed_run_root_bindings(rows, root):
    for index in range(4):
        argv = rows[index]["argv"]
        position = 7 if index == 1 else 6
        _need(len(argv) > position and argv[position] == root, "installed command run-root binding")
    infer = rows[4]["argv"]
    _need(
        len(infer) > 8
        and infer[6] == root + "/full-run"
        and infer[8] == root + "/full-run/inference-input.json",
        "installed command run-root binding",
    )


def _installed_handoff(plan):
    binding = plan["installed"]
    _installed_paths(binding)
    _installed_refs(binding)
    _installed_inputs(binding)
    _tool(plan["tool"])
    for row in plan["commands"]:
        _installed_argv(row["argv"])
    for row in plan["commands"]:
        _installed_command_identity_bound(row)
    _output_byte_bound(compact_bytes(plan), 65536)
    _installed_run_root_bindings(plan["commands"], _installed_run_root(binding))
    _sources(plan["source_files"], 17)
    sources = {row["path"]: row["sha256"] for row in plan["source_files"]}
    context = plan["context"]
    _need(type(context) is dict, "planned context sources")
    _output_context_sources(context.get("source_files"), sources)
    origins = plan["test_origins"]
    _need(type(origins) is list and len(origins) <= len(TESTS) + 2, "test origin cardinality")
    _origin_records(origins)
    for origin in origins:
        path = origin["path"]
        digest = origin["sha256"]
        _need(
            type(path) is str and type(digest) is str and sources.get(path) == digest,
            "planned test origin sources",
        )
    if len(origins) == len(TESTS) + 2:
        roles = []
        for origin in origins:
            test_id = origin["test_id"]
            path = origin["path"]
            _need(type(test_id) is str and type(path) is str, "planned test origin roles")
            roles.append((test_id, path))
        _need(roles == _output_test_roles(True), "planned test origin roles")


def _installed_commands(plan, context):
    """Validate a fixed physical profile without normalizing any argv token."""
    binding = _record(plan["installed"], INSTALLED_KEYS)
    _need(binding["format"] == "NN59-installed-zip-profile-v1", "installed profile format")
    _need((plan["tool"]["version"], plan["tool"]["abi"], plan["tool"]["platform"]) == ("3.13.17", "cpython-313", "linux"), "installed runtime profile")
    _installed_paths(binding)
    _installed_refs(binding)
    inputs = _installed_inputs(binding)
    paths = {r["name"]: r["path"] for r in inputs}
    flags = ["--dataset-file", paths["dataset.jsonl"], "--config-file", paths["run-config.json"], "--graph-file", paths["graph.json"]]
    rows = plan["commands"]
    _need(type(rows) is list and len(rows) == 5, "installed primary count")
    root = _installed_run_root(binding)
    for index, (row, command_id, purpose) in enumerate(zip(rows, OUTPUT_IDS, INSTALLED_PURPOSES, strict=True)):
        _record(row, INSTALLED_ID_KEYS)
        _need(row["command_id"] == command_id and row["test_id"] == TESTS[0] and row["purpose"] == purpose, "installed stable purpose")
        prefix = [binding["executable"], "-B", "-I"]
        prefix += ["-m", "scalar_affine_vm_experiment"] if index == 1 else [binding["instrumenter"]]
        if index < 4:
            run_id = ("full-run", "checkpoint-137", "prefix-137", "resumed-run")[index]
            args = ["resume" if index == 3 else "train", "--run-root", root]
            if index == 3:
                args += ["--source-run-id", "checkpoint-137"]
            args += ["--context-json", compact_bytes(dict(context, run_id=run_id)).decode()]
            if index in (1, 2):
                args += ["--checkpoint-at", "137"]
            args += flags
        else:
            args = ["infer", "--bundle-root", root + "/full-run", "--input-file", root + "/full-run/inference-input.json",
                    "--output-root", binding["log_root"] + "/exact-asset-infer", "--expected-inventory-sha256", "<inventory-sha256>"]
        argv = row["argv"]
        _installed_argv(argv)
        _need(argv == prefix + args and row["cwd"] == binding["cwd"], "installed physical argv/cwd")
        env = {"PATH": "/usr/bin:/bin", "LC_ALL": "C.UTF-8"}
        for key, kind in (("STEP", "steps"), ("FORWARD", "forwards"), ("COMPILE", "compiles"), ("ORIGIN", "origins")):
            env["NN59_TEST_" + key + "_LOG"] = binding["log_root"] + "/" + kind + "-" + purpose + ".json"
        _record(row["env"], tuple(env))
        _need(row["env"] == env, "installed environment")
        # Identity cap excludes all numeric diagnostic arrays in observation.
        _installed_command_identity_bound(row)


def _check_trace_cardinalities(command_id, row):
    """Require every command's complete step/compile/forward evidence tuple."""
    expected = next((entry for entry in TRACE_CARDINALITIES if entry[0] == command_id), None)
    _need(expected is not None, "unknown command trace identity")
    for key, count in zip(("steps", "compilations", "forwards"), expected[1:], strict=True):
        values = row[key]
        _need(type(values) is list, command_id + " " + key + " trace type")
        _need(len(values) == count, command_id + " " + key + " trace cardinality")


def _installed_observation(observation, plan):
    """Consume event/origin bytes; external artifact references are hash-only."""
    _record(observation["installed"], INSTALLED_KEYS)
    inputs = observation["installed"]["input_files"]
    _need(type(inputs) is list and len(inputs) == 3, "installed observed input bindings")
    for binding in inputs:
        _record(binding, ("name", "path"))
    _need(observation["installed"] == plan["installed"], "installed binding/reference mismatch")
    events = _record(observation["events"], ("format", "collected_tests", "tests"))
    _need(events["format"] == "NN59-local-test-events-v1" and events["collected_tests"] == list(TESTS), "installed collected tests")
    _need(type(events["tests"]) is list and len(events["tests"]) == 3, "installed event count")
    for event in events["tests"]:
        _record(event, ("id", "outcome"))
    _need(events["tests"] == observation["tests"], "installed event outcome contradiction")
    commands = observation["commands"]
    _need(type(commands) is list and len(commands) == 5, "installed observed primary count")
    sources = {r["path"]: r["sha256"] for r in plan["source_files"]}
    for index, (row, expected) in enumerate(zip(commands, plan["commands"], strict=True)):
        _record(row, INSTALLED_OBS_KEYS)
        _record(row["env"], tuple(expected["env"]))
        for key in INSTALLED_ID_KEYS:
            if key != "argv":
                _need(row[key] == expected[key], "installed observed " + key)
        origins = row["module_origins"]
        _need(type(origins) is list and len(origins) == (0 if index == 1 else 7), "installed origin count")
        if index == 1:
            _need(all(row[key] == [] for key in ("steps", "compilations", "forwards")), "plain checkpoint diagnostics")
        else:
            for origin, (module, source_root, relative) in zip(origins, INSTALLED_MODULES, strict=True):
                _record(origin, ("module", "file", "sha256"))
                _need(origin == {"module": module, "file": plan["installed"]["site_root"] + "/" + relative,
                                 "sha256": sources.get(source_root + relative)}, "installed origin/source identity")


def _check_output_semantics(files, prefix_raw, resumed, fresh_inference, context, inputs, commands):
    """One shared semantic observer; validated physical argv stays intact."""
    from .lifecycle import RunInputs, TrainingRun, infer

    run, receipt, inventory = _output_run(files, context, inputs)
    final = _output_steps(commands[0]["steps"], 0, 400, run.sequence_id, {"weight": 0.0, "bias": 0.0}, "full")
    _need(final == dict(run.state.parameters), "final observed state")
    _output_metrics(run, receipt, commands[0]["steps"])
    _output_checkpoint_metrics(run, commands[0]["steps"], "full")
    prefix = TrainingRun(RunInputs(files["dataset.jsonl"], files["run-config.json"], files["graph.json"], compact_bytes(context)), prefix_raw)
    _need(prefix.state.next_sample_index == 137, "prefix137 cursor")
    prefix_final = _output_steps(commands[2]["steps"], 0, 137, run.sequence_id, {"weight": 0.0, "bias": 0.0}, "prefix")
    _need(prefix_final == dict(prefix.state.parameters) and commands[0]["steps"][:137] == commands[2]["steps"], "prefix137 observation/state")
    _output_checkpoint_metrics(prefix, commands[2]["steps"], "prefix")
    resumed_context = dict(context, run_id="resumed-run")
    resumed_run, resumed_receipt, _ = _output_run(resumed, resumed_context, inputs)
    suffix = _output_steps(commands[3]["steps"], 137, 400, run.sequence_id, prefix_final, "resume")
    _output_checkpoint_metrics(resumed_run, commands[0]["steps"], "resume")
    _need(suffix == dict(resumed_run.state.parameters) and commands[0]["steps"][137:] == commands[3]["steps"], "resume suffix/state")
    _need(
        files["vm-state.json"] == resumed["vm-state.json"]
        and all(receipt[k] == resumed_receipt[k] for k in ("training_curve", "train_metrics", "validation_metrics", "test_metrics")),
        "resume metrics/state",
    )
    bundle = {n: files[n] for n in ("graph.json", "vm-state.json", "inventory.json")}
    expected_inference = infer(bundle, files["inference-input.json"], _digest(files["inventory.json"]))
    _need(fresh_inference == expected_inference == files["inference-output.json"], "fresh frozen inference")
    for command in commands:
        for key in ("compilations", "forwards"):
            _need(type(command[key]) is list and len(command[key]) <= 16, "frozen diagnostic cardinality")
        for compiled in command["compilations"]:
            _record(compiled, ("magic", "version", "model_id", "training_version", "edges", "opcodes"))
            _need(type(compiled["edges"]) is list and len(compiled["edges"]) == 3, "compiled edge count")
            for edge in compiled["edges"]:
                _record(edge, ("id", "from_node", "to_node", "weight"))
                _projection_weight(edge["weight"], "frozen compiled projection")
        for forward in command["forwards"]:
            _record(forward, ("model_id", "training_version", "inputs", "outputs", "edges", "opcodes"))
            _record(forward["inputs"], ("x",))
            _record(forward["outputs"], ("y",))
            _need(type(forward["edges"]) is list and len(forward["edges"]) == 3, "forward edge count")
            for edge in forward["edges"]:
                _record(edge, ("id", "weight"))
                _projection_weight(edge["weight"], "frozen forward observation")
    # Container kinds are established above, before any len/index operation.
    _need(len(commands[4]["compilations"]) == 1 and len(commands[4]["forwards"]) == 2, "frozen VM observations")
    projected = commands[4]["compilations"][0]
    expected_ops = ["LOAD_CONST", "LOAD_INPUT", "LOAD_EDGE_WEIGHT", "MUL", "LOAD_EDGE_WEIGHT", "MUL", "ADD", "STORE_OUTPUT"]
    expected_edges = [("00-weight", final["weight"]), ("01-bias", final["bias"]), ("02-output", 1.0)]
    projected_edges = [("00-weight", "x", "affine", final["weight"]), ("01-bias", "one", "affine", final["bias"]), ("02-output", "affine", "y", 1.0)]
    _need(
        projected["magic"] == "CANN"
        and type(projected["version"]) is int
        and projected["version"] == 0
        and projected["model_id"] is None
        and projected["training_version"] is None
        and projected["opcodes"] == expected_ops
        and [(e["id"], e["from_node"], e["to_node"], e["weight"]) for e in projected["edges"]] == projected_edges,
        "frozen compiled projection",
    )
    expected_rows = parse_json_bytes(fresh_inference)["results"]
    input_rows = parse_json_bytes(files["inference-input.json"])["rows"]
    for observed, actual, request in zip(commands[4]["forwards"], expected_rows, input_rows, strict=True):
        _near(observed["inputs"]["x"], float(request["x"]), "frozen observed input")
        _near(observed["outputs"]["y"], actual["score"], "frozen observed score")
        _need(
            observed["model_id"] is None
            and observed["training_version"] is None
            and observed["inputs"] == {"x": float(request["x"])}
            and observed["outputs"] == {"y": actual["score"]}
            and observed["opcodes"] == expected_ops
            and [(e["id"], e["weight"]) for e in observed["edges"]] == expected_edges,
            "frozen forward observation",
        )
    return inventory


def run_local_producer_output_check(plan_raw, *, capture):
    """Bind ONE supplied actual-output capture, retaining strict LOCAL limits.

    Plan identities come from an independent controller; callback data cannot
    authenticate that controller or its processes. No native service is acquired.
    This fixed arithmetic observer is not a new training implementation.
    """
    from .release_descriptor import _files

    parsed = _output_parse(plan_raw, 65536)
    installed = type(parsed) is dict and parsed.get("format") == "NN59-local-installed-output-plan-v1"
    plan = _record(parsed, (*OUTPUT_PLAN_KEYS, "installed") if installed else OUTPUT_PLAN_KEYS)
    _need(plan["format"] == ("NN59-local-installed-output-plan-v1" if installed else "NN59-local-output-plan-v1")
          and plan["mode"] == "LOCAL_DEVELOPMENT", "output mode/format")
    revision = plan["source_revision"]
    _need(type(revision) is str and re.fullmatch(r"[0-9a-f]{40}", revision) is not None and revision != "0" * 40, "output zero/invalid source")
    _sources(plan["source_files"], 17)
    _tool(plan["tool"])
    context = _output_context(plan, installed)
    if installed:
        _installed_commands(plan, context)
    else:
        _output_commands(plan["commands"], context)
    _need(type(plan["inputs"]) is list and len(plan["inputs"]) == 3, "three input identities")
    for row, name in zip(plan["inputs"], sorted(("dataset.jsonl", "run-config.json", "graph.json")), strict=True):
        _record(row, ("name", "bytes", "sha256"))
        _need(row["name"] == name and type(row["bytes"]) is int and 0 < row["bytes"] <= 4096, "input identity")
        _hash(row["sha256"])
    _need(callable(capture), "capture capability required")
    result = capture(plan_raw)
    _need(type(result) is tuple and len(result) == 5, "output capture shape")
    raw, files, prefix_raw, resumed, fresh_inference = result
    _files(files)
    _files(resumed)
    _need(
        type(prefix_raw) is bytes and 0 < len(prefix_raw) <= 32768 and type(fresh_inference) is bytes and 0 < len(fresh_inference) <= 4096, "capture byte caps"
    )
    keys = ("format", "source_revision", "source_files", "tool", "test_origins", "tests", "commands")
    observation = _record(_output_parse(raw, 1048576), (*keys, "installed", "events") if installed else keys)
    _need(observation["format"] == ("NN59-local-installed-output-observation-v1" if installed else "NN59-local-output-observation-v1"), "output observation format")
    _sources(observation["source_files"], 17)
    _tool(observation["tool"])
    _origins(observation["test_origins"], plan["test_origins"])
    for key in ("source_revision", "source_files", "tool", "test_origins"):
        _need(observation[key] == plan[key], "captured " + key + " differs")
    _need(type(observation["tests"]) is list and len(observation["tests"]) == (3 if installed else 1), "output test observation count")
    for test in observation["tests"]:
        _record(test, ("id", "outcome"))
    _need(observation["tests"] == [{"id": test, "outcome": "pass"} for test in (TESTS if installed else TESTS[:1])], "output test observation")
    if installed:
        _installed_observation(observation, plan)
    commands = observation["commands"]
    _need(type(commands) is list and len(commands) == 5, "captured command count")
    for row, expected in zip(commands, plan["commands"], strict=True):
        if not installed:
            _record(row, OUTPUT_COMMAND_KEYS)
        argv = [(_digest(files["inventory.json"]) if token == "<inventory-sha256>" else token) for token in expected["argv"]]
        _need(row["command_id"] == expected["command_id"] and row["argv"] == argv
              and (installed or row["cwd_id"] == expected["cwd_id"]), "captured command/argv/cwd")
        _need(type(row["returncode"]) is int and row["returncode"] == 0, "captured command failed")
        for key in ("stdout", "stderr"):
            _need(type(row[key]) is str and len(row[key].encode()) <= 4096, "captured status cap")
    inventory = _check_output_semantics(files, prefix_raw, resumed, fresh_inference, context, plan["inputs"], commands)
    for row in commands:
        _check_trace_cardinalities(row["command_id"], row)
    return compact_bytes(
        {
            "format": "NN59-local-installed-output-admission-v1" if installed else "NN59-local-output-admission-v1",
            "status": "LOCAL_DEVELOPMENT",
            "publishable": False,
            "producer_qualified": False,
            "descriptor_admitted": False,
            "evidence_commit": None,
            "source_revision": revision,
            "observation_sha256": _digest(raw),
            "payloads": inventory,
            **({"artifact_manifest_sha256": plan["installed"]["artifact_manifest_sha256"]} if installed else {}),
        }
    )
