"""Deterministic tests for collection, replay, analysis, and the executable workload."""

from __future__ import annotations

import ast
import importlib.util
import io
import json
import math
import random
import re
import statistics
from collections.abc import Callable, Iterator
from contextlib import contextmanager, redirect_stderr, redirect_stdout
from pathlib import Path
from types import SimpleNamespace

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from microbenchmark import Config, Observation, Report, analyze, array_driver, collect
from microbenchmark.array_driver import ARRAY, ONE_PASS, indexed, iterated


class _ExcInfo:
    """Captured exception container mimicking pytest.ExceptionInfo."""

    def __init__(self) -> None:
        self.value: BaseException | None = None


@contextmanager
def _raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[_ExcInfo]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
    info = _ExcInfo()
    try:
        yield info
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        info.value = exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


class _Approx:
    """Minimal tolerance matcher replacing ``pytest.approx`` for scalars/sequences."""

    def __init__(
        self, expected: object, *, rel: float = 1e-6, abs: float = 1e-12
    ) -> None:
        self.expected = expected
        self.rel = rel
        self.abs = abs

    def _scalar_eq(self, a: object, b: object) -> bool:
        if (
            not isinstance(a, (int, float))
            or isinstance(a, bool)
            or not isinstance(b, (int, float))
            or isinstance(b, bool)
        ):
            return False
        tol = max(self.abs, self.rel * max(math.fabs(float(a)), math.fabs(float(b))))
        return math.fabs(float(a) - float(b)) <= tol

    def __eq__(self, actual: object) -> bool:
        if isinstance(self.expected, (list, tuple)) and isinstance(
            actual, (list, tuple)
        ):
            return len(self.expected) == len(actual) and all(
                self._scalar_eq(a, b)
                for a, b in zip(actual, self.expected, strict=True)
            )
        return self._scalar_eq(actual, self.expected)

    def __repr__(self) -> str:
        return f"_approx({self.expected!r}, rel={self.rel!r}, abs={self.abs!r})"


def _approx(expected: object, *, rel: float = 1e-6, abs: float = 1e-12) -> _Approx:
    return _Approx(expected, rel=rel, abs=abs)


FIXTURE = Path(__file__).with_name("microbenchmark-pairs-v1.json")
if not FIXTURE.exists():
    FIXTURE = (
        Path(__file__).resolve().parents[4]
        / "specs/fixtures/microbenchmark-pairs-v1.json"
    )
PORTABLE = json.loads(FIXTURE.read_text(encoding="utf-8"))


def fixed_clock(durations):
    values = iter(value for duration in durations for value in (0, duration))
    now = 0

    def clock():
        nonlocal now
        now += next(values)
        return now

    return clock


def good(batch):
    return ONE_PASS * batch


def test_calibration_balanced_schedule_replay_and_seed_reproducibility():
    # Calibration is 5 ns per side; each pair consumes two more 5 ns intervals.
    config = Config(pairs=5, target_ns=5, seed=99)
    first = collect(good, good, ONE_PASS, config, fixed_clock([5] * 12))
    second = collect(good, good, ONE_PASS, config, fixed_clock([5] * 12))
    assert first.batch_size == 1
    assert [row.order for row in first.pairs].count("baseline-first") == 3
    assert [row.order for row in first.pairs] == [row.order for row in second.pairs]
    replay = Report.from_dict(json.loads(json.dumps(first.to_dict())))
    assert replay.to_dict() == first.to_dict()


def test_analyze_pair_limit_before_ratio_work():
    pair = Observation(1, 1, "baseline-first")
    with _raises(ValueError, match="10000"):
        analyze([pair] * 10_001)
    assert analyze([pair] * 10_000).ratio == 1.0


_VALID_WORKLOADS = [
    "indexed-array-sum-4096",
    "dependent-link-order",
    " \tx",
    "\u2003",
    "\xa0",
    "🚀",
]


def _check_report_replay_validates_workload_before_core_projection(
    workload: str,
) -> None:
    core = collect(
        good, good, ONE_PASS, Config(pairs=2, target_ns=5), fixed_clock([5] * 6)
    ).to_dict()
    raw = {
        **core,
        "workload": workload,
        "invocation": [],
        "revision": "producer-revision",
        "runtime": "producer-runtime",
        "os": "windows",
        "arch": "amd64",
        "profile": "native-go",
    }
    original = json.dumps(raw)
    assert Report.from_dict(raw).to_dict() == core
    assert json.dumps(raw) == original
    assert Report.from_dict(core).to_dict() == core


_INVALID_WORKLOADS = [
    "",
    " ",
    "\t",
    "\n",
    "\r",
    "\v",
    "\f",
    " \t\n\r\v\f",
    "\0",
    "x\0y",
    None,
    42,
    True,
    [],
    {},
    "\ud800",
    "\udfff",
]


def _check_report_replay_rejects_invalid_workload_metadata(workload: object) -> None:
    raw = collect(
        good, good, ONE_PASS, Config(pairs=2, target_ns=5), fixed_clock([5] * 6)
    ).to_dict()
    raw.update(
        {
            "workload": workload,
            "invocation": [],
            "revision": "revision",
            "runtime": "runtime",
            "os": "linux",
            "arch": "x86_64",
        }
    )
    with _raises(ValueError, match="workload"):
        Report.from_dict(raw)


def core_report_mapping(pairs=2):
    return collect(
        good,
        good,
        ONE_PASS,
        Config(pairs=pairs, target_ns=5),
        fixed_clock([5] * (2 * (pairs + 1))),
    ).to_dict()


_UNKNOWN_FIELD_PATHS: list[tuple[tuple[object, ...], str]] = [
    ((), "unexpected"),
    (("config",), "unexpected"),
    (("pairs", 0), "unexpected"),
    (("analysis",), "unexpected"),
]


def _check_report_replay_rejects_unknown_fields_at_each_object_depth(
    path: tuple[object, ...], key: str
) -> None:
    raw = core_report_mapping()
    target = raw
    for component in path:
        target = target[component]
    target[key] = 1
    with _raises(ValueError, match="unknown fields"):
        Report.from_dict(raw)


def test_report_replay_rejects_unbalanced_pair_orders():
    raw = core_report_mapping(3)
    for pair in raw["pairs"]:
        pair["order"] = "candidate-first"
    with _raises(ValueError, match="unbalanced"):
        Report.from_dict(raw)


_INVALID_METADATA_GROUPS = [
    {"workload": "other"},
    {"profile": "native"},
    {"workload": "other", "invocation": []},
    {
        "workload": "other",
        "invocation": [],
        "revision": "rev",
        "runtime": "runtime",
        "os": "linux",
        "arch": "x86_64",
        "profile": "",
    },
]


def _check_report_replay_rejects_partial_or_invalid_metadata_group(
    metadata: dict[str, object],
) -> None:
    raw = core_report_mapping()
    raw.update(metadata)
    with _raises(ValueError):
        Report.from_dict(raw)


def test_report_replay_accepts_empty_invocation_and_empty_arguments():
    raw = core_report_mapping()
    raw.update(
        {
            "workload": "producer-workload",
            "invocation": ["", "  "],
            "revision": "revision",
            "runtime": "runtime",
            "os": "linux",
            "arch": "x86_64",
            "profile": "profile",
        }
    )
    assert Report.from_dict(raw).to_dict() == {
        key: raw[key] for key in ("config", "batch_size", "pairs", "analysis")
    }
    raw["invocation"] = []
    assert Report.from_dict(raw).to_dict()["pairs"] == raw["pairs"]


_INVALID_METADATA_VALUES: list[tuple[str, object]] = [
    ("revision", "rev\0ision"),
    ("runtime", "runtime\0"),
    ("os", "linux\0"),
    ("arch", "x86_64\0"),
    ("profile", "profile\0"),
    ("invocation", ["ok", "bad\0arg"]),
    ("invocation", ["\ud800"]),
]


def _check_report_replay_rejects_nul_or_malformed_unicode_in_metadata(
    field: str, value: object
) -> None:
    raw = core_report_mapping()
    raw.update(
        {
            "workload": "producer-workload",
            "invocation": [],
            "revision": "revision",
            "runtime": "runtime",
            "os": "linux",
            "arch": "x86_64",
            "profile": "profile",
        }
    )
    raw[field] = value
    with _raises(ValueError):
        Report.from_dict(raw)


def test_calibration_doubles_to_target_and_fails_at_limit():
    calls = []

    def workload(batch):
        calls.append(batch)
        return ONE_PASS * batch

    result = collect(
        workload,
        workload,
        ONE_PASS,
        Config(pairs=1, target_ns=8, max_batch=4),
        fixed_clock([0, 0, 8, 8, 1, 1]),
    )
    assert result.batch_size == 2
    assert calls[:6] == [1, 1, 1, 1, 2, 2]
    with _raises(ValueError, match="calibration limit"):
        collect(
            good,
            good,
            ONE_PASS,
            Config(pairs=1, target_ns=9, max_batch=2),
            fixed_clock([1] * 6),
        )


_BAD_CHECKSUMS = [-1, 2**63]


def _check_bad_checksum_or_clock_arithmetic(bad: int) -> None:
    with _raises(ValueError):
        collect(good, good, bad, Config(pairs=1))


_INVALID_CONFIGS = [
    Config(pairs=0),
    Config(pairs=10_001),
    Config(pairs=True),
    Config(confidence_percent=0),
    Config(confidence_percent=100),
    Config(confidence_percent=True),
    Config(minimum_factor=1),
    Config(minimum_factor=float("inf")),
    Config(seed=2**63),
    Config(seed=-(2**63) - 1),
    Config(target_ns=0),
    Config(max_batch=0),
    Config(target_ns=2**63),
]


def _check_invalid_collector_config(config: Config) -> None:
    called = []

    def workload(batch):
        called.append(batch)
        return ONE_PASS * batch

    with _raises(ValueError):
        collect(workload, workload, ONE_PASS, config)
    assert called == []


def test_integer_factor_normalizes_to_binary64_in_config_and_report():
    config = Config(pairs=1, minimum_factor=2, target_ns=1)
    report = collect(good, good, ONE_PASS, config, fixed_clock([1] * 4))
    assert type(config.minimum_factor) is float
    assert type(report.to_dict()["config"]["minimum_factor"]) is float


def test_warmup_rejects_invalid_checksum_and_propagates_workload_errors():
    with _raises(ValueError, match="mismatch"):
        collect(lambda batch: 0, good, ONE_PASS, Config(pairs=1))
    with _raises(ValueError, match="checksum must fit"):
        collect(lambda batch: True, good, ONE_PASS, Config(pairs=1))
    with _raises(RuntimeError, match="warm failed"):
        collect(
            lambda batch: (_ for _ in ()).throw(RuntimeError("warm failed")),
            good,
            ONE_PASS,
        )


def test_checksum_overflow_is_checked_before_batch_workload_or_clock():
    maximum = 2**63 - 1
    calls = []
    clock_calls = []

    def workload(batch):
        calls.append(batch)
        return maximum * batch

    def clock():
        clock_calls.append(None)
        return len(clock_calls)

    with _raises(ValueError, match="batch checksum arithmetic"):
        collect(
            workload,
            workload,
            maximum,
            Config(pairs=1, target_ns=2, max_batch=2),
            clock,
        )
    # Two warmups and the two size-one calibration calls happened; size two was
    # rejected before asking the workload or clock to do any timed work.
    assert calls == [1, 1, 1, 1]
    assert len(clock_calls) == 4


def test_timed_workload_error_propagates_without_a_partial_report():
    calls = 0

    def fails_after_warmup(batch):
        nonlocal calls
        calls += 1
        if calls > 1:
            raise RuntimeError("timed failure")
        return ONE_PASS * batch

    with _raises(RuntimeError, match="timed failure"):
        collect(fails_after_warmup, good, ONE_PASS, Config(pairs=1), fixed_clock([1]))


_INVALID_START_TICKS = [True, -1, 2**63]


def _check_invalid_start_ticks(invalid: object) -> None:
    with _raises(ValueError, match="clock"):
        collect(good, good, ONE_PASS, Config(pairs=1), lambda: invalid)


_INVALID_END_TICKS = [[0, True], [0, -1], [0, 2**63]]


def _check_invalid_end_ticks(ticks: list[object]) -> None:
    values = iter(ticks)
    with _raises(ValueError, match="clock"):
        collect(good, good, ONE_PASS, Config(pairs=1), lambda: next(values))


_BAD_TIMED_CHECKSUMS = [True, 1.0, 0, 2**63]


def _check_timed_batch_bad_checksum(bad_checksum: object) -> None:
    calls = 0

    def candidate(batch):
        nonlocal calls
        calls += 1
        return ONE_PASS * batch if calls == 1 else bad_checksum

    with _raises(ValueError):
        collect(
            good,
            candidate,
            ONE_PASS,
            Config(pairs=1, target_ns=1),
            fixed_clock([1, 1, 1]),
        )


def test_zero_measurement_error_and_regressing_clock():
    with _raises(ValueError, match="positive"):
        collect(
            good,
            good,
            ONE_PASS,
            Config(pairs=1, target_ns=1),
            fixed_clock([1, 1, 0, 1]),
        )
    clock = iter([5, 4])
    with _raises(ValueError, match="clock"):
        collect(good, good, ONE_PASS, Config(pairs=1), lambda: next(clock))


def _check_shared_fixture_replay(case: dict[str, object]) -> None:
    result = analyze(
        [
            Observation(case["baseline_ns"], candidate, "baseline-first")
            for candidate in case["candidate_ns"]
        ],
        PORTABLE["confidence_percent"],
        PORTABLE["minimum_factor"],
    )
    assert result.ratio == _approx(case["ratio"])
    assert (
        result.interval == _approx(case["interval"])
        if case["interval"]
        else result.interval is None
    )
    assert result.verdict == case["verdict"]


def test_large_int64_ratio_uses_binary64_operands():
    top = 2**63 - 1
    result = analyze([Observation(top - 7, top - 3, "candidate-first")])
    assert result.ratio == float(top - 3) / float(top - 7)


_MALFORMED_OBSERVATIONS = [
    None,
    Observation(0, 1, "baseline-first"),
    Observation(1, 0, "baseline-first"),
    Observation(True, 1, "baseline-first"),
    Observation(1, 2**63, "candidate-first"),
    Observation(1, 1, None),
]


def _check_malformed_observation(observation: object) -> None:
    with _raises(ValueError):
        analyze([observation])


_BAD_FACTORS = [
    ("bool", True),
    ("infinity", float("inf")),
    ("nan", float("nan")),
    ("huge-int", 10**10000),
]


def _check_bad_factor(factor: object) -> None:
    with _raises(ValueError, match="factor"):
        analyze([Observation(1, 1, "baseline-first")], minimum_factor=factor)


_INVALID_ANALYSIS_INPUTS = [
    ([], 95, 1.05),
    ([Observation(1, 1, "baseline-first")], 0, 1.05),
    ([Observation(1, 1, "baseline-first")], 95, 1),
]


def _check_invalid_analysis_input(
    pairs: list[Observation], confidence: int, factor: float
) -> None:
    with _raises(ValueError):
        analyze(pairs, confidence, factor)


def test_analysis_validates_order_and_zero_calibration_can_expand():
    with _raises(ValueError, match="order"):
        analyze([Observation(1, 1, "first-ish")])
    # Zero calibration intervals trigger doubling; positive measured intervals pass.
    report = collect(
        good,
        good,
        ONE_PASS,
        Config(pairs=1, target_ns=2, max_batch=2),
        fixed_clock([0, 0, 2, 2, 1, 1]),
    )
    assert report.batch_size == 2


def test_report_rejects_invalid_order_and_interval_shape():
    report = collect(
        good, good, ONE_PASS, Config(pairs=1, target_ns=1), fixed_clock([1] * 4)
    ).to_dict()
    report["pairs"][0]["order"] = "sideways"
    with _raises(ValueError, match="order"):
        Report.from_dict(report)
    report = collect(
        good, good, ONE_PASS, Config(pairs=1, target_ns=1), fixed_clock([1] * 4)
    ).to_dict()
    report["analysis"]["interval"] = {"low": 1, "high": 1}
    with _raises(ValueError, match="interval"):
        Report.from_dict(report)
    report = collect(
        good, good, ONE_PASS, Config(pairs=1, target_ns=1), fixed_clock([1] * 4)
    ).to_dict()
    report["batch_size"] = 2**63
    with _raises(ValueError, match="batch_size"):
        Report.from_dict(report)
    report = collect(
        good, good, ONE_PASS, Config(pairs=1, target_ns=1), fixed_clock([1] * 4)
    ).to_dict()
    report["analysis"]["ratio"] = 2.0
    with _raises(ValueError, match="analysis does not match"):
        Report.from_dict(report)


_REPORT_MUTATIONS = [
    ("config-type", lambda report: report.update(config=None)),
    ("missing-config-field", lambda report: report["config"].pop("seed")),
    ("pairs-type", lambda report: report.update(pairs=None)),
    ("row-type", lambda report: report.update(pairs=[None])),
    ("duration-type", lambda report: report["pairs"][0].update(candidate_ns=True)),
    ("missing-duration", lambda report: report["pairs"][0].pop("baseline_ns")),
    ("analysis-type", lambda report: report.update(analysis=None)),
    (
        "boolean-interval",
        lambda report: report["analysis"].update(interval=[True, 1.0]),
    ),
    (
        "large-int-interval",
        lambda report: report["analysis"].update(interval=[10**10000, 1.0]),
    ),
    ("boolean-ratio", lambda report: report["analysis"].update(ratio=True)),
    ("verdict-type", lambda report: report["analysis"].update(verdict=None)),
]


def _check_report_from_dict_rejects_malformed(
    mutation: Callable[[dict], object],
) -> None:
    report = collect(
        good, good, ONE_PASS, Config(pairs=1, target_ns=1), fixed_clock([1] * 4)
    ).to_dict()
    mutation(report)
    with _raises(ValueError):
        Report.from_dict(report)


def test_report_from_dict_rejects_non_object_and_wrong_pair_count():
    with _raises(ValueError, match="object"):
        Report.from_dict(None)
    report = collect(
        good, good, ONE_PASS, Config(pairs=1, target_ns=1), fixed_clock([1] * 4)
    ).to_dict()
    report["pairs"] = []
    with _raises(ValueError, match="pair count"):
        Report.from_dict(report)


def test_seeded_generated_analysis_properties():
    rng = random.Random(72390)
    for _ in range(150):
        raw = [
            (rng.randint(1, 10_000), rng.randint(1, 10_000))
            for _ in range(rng.randint(1, 20))
        ]
        observations = [
            Observation(
                baseline, candidate, rng.choice(["baseline-first", "candidate-first"])
            )
            for baseline, candidate in raw
        ]
        report = analyze(observations, rng.randint(1, 99), 1.1)
        raw_ratios = [
            float(row.candidate_ns) / float(row.baseline_ns) for row in observations
        ]
        assert report.ratio == statistics.median(raw_ratios)
        assert analyze(list(reversed(observations)), 95, 1.1).ratio == report.ratio
        scaled = [
            Observation(row.baseline_ns * 7, row.candidate_ns * 7, row.order)
            for row in observations
        ]
        assert analyze(scaled, 95, 1.1).ratio == report.ratio
        if report.interval is not None:
            assert 0 < report.interval[0] <= report.interval[1]


def test_array_workload_correctness_and_cli_json_entrypoint():
    assert len(ARRAY) == 4096
    assert ONE_PASS == 511533
    assert indexed(2) == iterated(2) == ONE_PASS * 2
    args = ["--pairs", "1", "--target-ns", "1", "--revision", "abc123"]

    def deterministic_collect(baseline, candidate, checksum, config):
        return collect(baseline, candidate, checksum, config, fixed_clock([1, 1, 1, 1]))

    buf1 = io.StringIO()
    with redirect_stdout(buf1):
        array_driver.main(args, collect_fn=deterministic_collect)
    first = buf1.getvalue()
    buf2 = io.StringIO()
    with redirect_stdout(buf2):
        array_driver.main(args, collect_fn=deterministic_collect)
    second = buf2.getvalue()
    assert first == second
    result = json.loads(first)
    assert result["workload"] == "indexed-array-sum-4096"
    assert result["revision"] == "abc123"
    assert isinstance(result["invocation"], list)
    assert all(key in result for key in ("runtime", "os", "arch"))
    assert result["os"], "OS metadata must remain nonempty"
    assert result["arch"], "architecture metadata must remain nonempty"
    assert (result["os"], result["arch"]) == array_driver._platform_metadata()
    assert Report.from_dict(
        {key: result[key] for key in ("config", "batch_size", "pairs", "analysis")}
    )


def test_platform_metadata_uses_constants_and_nonempty_fallback() -> None:
    host = SimpleNamespace(
        platform="test-os",
        implementation=SimpleNamespace(_multiarch="test-arch"),
    )
    assert array_driver._platform_metadata(host) == ("test-os", "test-arch")

    bare = SimpleNamespace(platform="", implementation=SimpleNamespace())
    assert array_driver._platform_metadata(bare) == ("unknown", "unknown")


def _platform_probes(source: str) -> list[str]:
    """What in ``source`` could reach ``platform`` beyond ``python_version``.

    ``platform.system()`` and friends may spawn commands or read the registry.
    The only use allowed is the plain ``import platform`` followed by
    ``platform.python_version``. Exactly these are reported:

    * ``import platform as x``, ``import platform.x`` and
      ``from platform import ...``;
    * an imported name ``platform`` from any module;
    * the bare name ``platform`` used other than as
      ``platform.python_version``;
    * a ``.platform`` attribute on anything but the name ``sys``. The one
      other read allowed is the exact statement ``os_name = source.platform``
      inside ``_platform_metadata``, where ``source`` is ``sys`` or a test's
      stand-in for its constants;
    * a string constant equal to ``"platform"``, wherever it appears;
    * a call to ``exec``, ``eval`` or ``compile``, bare or via ``builtins``.

    This reads the source and is a guard against slips, not a sandbox: a
    name assembled at run time (``"plat" + "form"``) or a builtin reached
    under another name gets past it.
    """
    tree = ast.parse(source)
    allowed = {
        id(node.value)
        for node in ast.walk(tree)
        if isinstance(node, ast.Attribute) and node.attr == "python_version"
    }
    constant_reads = {
        id(statement.value)
        for function in ast.walk(tree)
        if isinstance(function, ast.FunctionDef)
        and function.name == "_platform_metadata"
        for statement in ast.walk(function)
        if isinstance(statement, ast.Assign)
        and ast.unparse(statement) == "os_name = source.platform"
    }
    found: list[str] = []
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            found += [
                "aliased or sub-module import"
                for name in node.names
                if name.name.split(".")[0] == "platform"
                and (name.asname is not None or name.name != "platform")
            ]
        elif isinstance(node, ast.ImportFrom):
            if node.level == 0 and (node.module or "").split(".")[0] == "platform":
                found.append("from import")
            found += [
                "imports a name called platform"
                for name in node.names
                if name.name == "platform"
            ]
        elif isinstance(node, ast.Name):
            if node.id == "platform" and id(node) not in allowed:
                found.append("bare use of the module")
        elif isinstance(node, ast.Attribute):
            if (
                node.attr == "platform"
                and id(node) not in constant_reads
                and not (isinstance(node.value, ast.Name) and node.value.id == "sys")
            ):
                found.append("platform attribute")
        elif isinstance(node, ast.Constant):
            if node.value == "platform":
                found.append("the module's name as a string")
        elif isinstance(node, ast.Call):
            func = node.func
            if isinstance(func, ast.Attribute):
                base = getattr(func.value, "id", None)
                callee = func.attr if base == "builtins" else None
            else:
                callee = getattr(func, "id", None)
            if callee in {"exec", "eval", "compile"}:
                found.append("runs code from a value")
    return found


def test_source_never_probes_the_host_platform() -> None:
    """Every module that runs during a benchmark passes the check."""
    modules: list[Path] = []
    for name in ("microbenchmark", "rank_statistics"):
        spec = importlib.util.find_spec(name)
        assert spec is not None and spec.origin is not None, name
        modules += Path(spec.origin).parent.rglob("*.py")
    assert len(modules) >= 5
    for path in modules:
        assert _platform_probes(path.read_text(encoding="utf-8")) == [], path


def test_platform_probe_check_rejects_each_way_in() -> None:
    """Negative control: the check must actually catch what it claims to."""
    for hostile in (
        "import sys\nsys.modules.get('platform').system()",
        "__import__(name='platform').system()",
        "from importlib import import_module as load\nload('platform').system()",
        "import uuid\nuuid.platform.system()",
        "from uuid import platform as p\np.system()",
        "exec('import platform; platform.system()')",
        "def f(source):\n    os_name = source.platform",
        "def _platform_metadata(source):\n    source.platform.system()",
        "import platform as p\np.system()",
        "from platform import system\nsystem()",
        "import platform\nplatform.system()",
        "import platform\nalias = platform",
        "import platform\ngetattr(platform, 'machine')()",
        "__import__('platform').system()",
        "import sys\nsys.modules['platform'].system()",
    ):
        assert _platform_probes(hostile), hostile
    assert _platform_probes("import platform\nplatform.python_version()") == []


def test_cli_help_and_invalid_configuration_are_user_facing():
    help_buf = io.StringIO()
    with redirect_stdout(help_buf), _raises(SystemExit) as help_exit:
        array_driver.main(["--help"])
    assert help_exit.value is not None and help_exit.value.code == 0
    help_text = help_buf.getvalue()
    for option in (
        "--pairs",
        "--confidence",
        "--factor",
        "--seed",
        "--target-ns",
        "--max-batch",
        "--revision",
    ):
        assert option in help_text

    def validate_config(_baseline, _candidate, _checksum, config):
        config.validate()

    err_buf = io.StringIO()
    with redirect_stderr(err_buf), _raises(SystemExit) as error_exit:
        array_driver.main(["--pairs", "0"], collect_fn=validate_config)
    assert error_exit.value is not None and error_exit.value.code == 2
    assert "pairs must be from 1 through 10000" in err_buf.getvalue()


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all microbenchmark tests into a deterministic Suite."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if name.startswith("test_") and callable(obj):
            suite.add(name, _wrap(obj))
    for idx, bad in enumerate(_BAD_CHECKSUMS):
        suite.add(
            f"test_bad_checksum_or_clock_arithmetic_is_rejected/case-{idx}",
            _wrap(lambda b=bad: _check_bad_checksum_or_clock_arithmetic(b)),
        )
    for idx, cfg in enumerate(_INVALID_CONFIGS):
        suite.add(
            f"test_invalid_collector_configs_fail_before_workloads/case-{idx}",
            _wrap(lambda c=cfg: _check_invalid_collector_config(c)),
        )
    for idx, invalid in enumerate(_INVALID_START_TICKS):
        suite.add(
            f"test_clock_rejects_invalid_start_ticks/case-{idx}",
            _wrap(lambda v=invalid: _check_invalid_start_ticks(v)),
        )
    for idx, ticks in enumerate(_INVALID_END_TICKS):
        suite.add(
            f"test_clock_rejects_invalid_end_ticks/case-{idx}",
            _wrap(lambda t=ticks: _check_invalid_end_ticks(t)),
        )
    for idx, bad_checksum in enumerate(_BAD_TIMED_CHECKSUMS):
        suite.add(
            f"test_timed_batch_rejects_invalid_or_wrong_checksum/case-{idx}",
            _wrap(lambda bc=bad_checksum: _check_timed_batch_bad_checksum(bc)),
        )
    for case in PORTABLE["cases"]:
        suite.add(
            f"test_shared_fixture_replay/{case['name']}",
            _wrap(lambda c=case: _check_shared_fixture_replay(c)),
        )
    for idx, obs in enumerate(_MALFORMED_OBSERVATIONS):
        suite.add(
            f"test_analysis_rejects_malformed_observations/case-{idx}",
            _wrap(lambda o=obs: _check_malformed_observation(o)),
        )
    for label, factor in _BAD_FACTORS:
        suite.add(
            f"test_factor_rejects_non_binary64_or_unrepresentable_values/{label}",
            _wrap(lambda f=factor: _check_bad_factor(f)),
        )
    for idx, (pairs, confidence, factor) in enumerate(_INVALID_ANALYSIS_INPUTS):
        suite.add(
            f"test_invalid_analysis_inputs/case-{idx}",
            _wrap(
                lambda p=pairs, c=confidence, f=factor: _check_invalid_analysis_input(
                    p, c, f
                )
            ),
        )
    for label, mutation in _REPORT_MUTATIONS:
        suite.add(
            f"test_report_from_dict_rejects_malformed_json_shapes/{label}",
            _wrap(lambda m=mutation: _check_report_from_dict_rejects_malformed(m)),
        )
    for idx, workload in enumerate(_VALID_WORKLOADS):
        suite.add(
            f"test_report_replay_validates_workload_before_core_projection/case-{idx}",
            _wrap(
                lambda w=workload: (
                    _check_report_replay_validates_workload_before_core_projection(w)
                )
            ),
        )
    for idx, workload in enumerate(_INVALID_WORKLOADS):
        suite.add(
            f"test_report_replay_rejects_invalid_workload_metadata/case-{idx}",
            _wrap(
                lambda w=workload: (
                    _check_report_replay_rejects_invalid_workload_metadata(w)
                )
            ),
        )
    for idx, (path, key) in enumerate(_UNKNOWN_FIELD_PATHS):
        suite.add(
            f"test_report_replay_rejects_unknown_fields_at_each_object_depth/case-{idx}",
            _wrap(
                lambda p=path, k=key: (
                    _check_report_replay_rejects_unknown_fields_at_each_object_depth(
                        p, k
                    )
                )
            ),
        )
    for idx, metadata in enumerate(_INVALID_METADATA_GROUPS):
        suite.add(
            f"test_report_replay_rejects_partial_or_invalid_metadata_group/case-{idx}",
            _wrap(
                lambda m=metadata: (
                    _check_report_replay_rejects_partial_or_invalid_metadata_group(m)
                )
            ),
        )
    for idx, (field, value) in enumerate(_INVALID_METADATA_VALUES):
        suite.add(
            f"test_report_replay_rejects_nul_or_malformed_unicode_in_metadata/case-{idx}",
            _wrap(
                lambda f=field, v=value: (
                    _check_report_replay_rejects_nul_or_malformed_unicode_in_metadata(
                        f, v
                    )
                )
            ),
        )
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
