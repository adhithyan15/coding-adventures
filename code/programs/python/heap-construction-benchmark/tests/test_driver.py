"""Collector contract and construction-workload checks."""

from __future__ import annotations

import ast
import importlib.util
import io
import json
import random
from collections.abc import Callable
from pathlib import Path
from types import SimpleNamespace

from _harness import parametrize, raises
from microbenchmark import Report

from heap_construction_benchmark import driver


def ticking_clock(step: int = 1) -> Callable[[], int]:
    tick = 0

    def now() -> int:
        nonlocal tick
        tick += step
        return tick

    return now


def test_builders_match_same_input_and_checksum_without_draining_inputs() -> None:
    values = (9, -4, 9, 2, 100, -100)
    snapshot = values[:]
    repeated = driver.build_by_repeated_push(values)
    floyd = driver.build_by_floyd(values)
    assert repeated.to_array() != []
    assert floyd.to_array() != []
    assert [repeated.pop() for _ in range(len(repeated))] == sorted(values)
    assert [floyd.pop() for _ in range(len(floyd))] == sorted(values)
    assert values == snapshot

    baseline = driver.make_batch(driver.build_by_repeated_push, values)
    candidate = driver.make_batch(driver.build_by_floyd, values)
    per_instance = driver.checksum_for(values)
    assert baseline(4) == candidate(4) == per_instance * 4


def test_driver_uses_fake_clock_and_emits_replayable_standard_report() -> None:
    stdout = io.StringIO()
    stderr = io.StringIO()
    argv = [
        "--size",
        "12",
        "--pairs",
        "5",
        "--target-ns",
        "1",
        "--seed",
        "44",
        "--revision",
        "spec-test",
    ]

    assert driver.run(argv, stdout, stderr, ticking_clock()) == 0
    document = json.loads(stdout.getvalue())
    core = {key: document[key] for key in ("config", "batch_size", "pairs", "analysis")}
    report = Report.from_dict(core)
    assert report.config.pairs == 5
    assert report.batch_size == 1
    assert document["workload"] == driver.WORKLOAD
    assert document["invocation"][-len(argv) :] == argv
    assert document["revision"] == "spec-test"
    assert document["runtime"]
    assert document["os"]
    assert document["arch"]
    assert (document["os"], document["arch"]) == driver._platform_metadata()
    assert [pair.order for pair in report.pairs].count("baseline-first") == 3
    assert [pair.order for pair in report.pairs].count("candidate-first") == 2


def test_platform_metadata_uses_constants_and_nonempty_fallback() -> None:
    host = SimpleNamespace(
        platform="test-os",
        implementation=SimpleNamespace(_multiarch="test-arch"),
    )
    assert driver._platform_metadata(host) == ("test-os", "test-arch")

    bare = SimpleNamespace(platform="", implementation=SimpleNamespace())
    assert driver._platform_metadata(bare) == ("unknown", "unknown")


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
    for name in (
        "heap",
        "heap_construction_benchmark",
        "microbenchmark",
        "rank_statistics",
    ):
        spec = importlib.util.find_spec(name)
        assert spec is not None and spec.origin is not None, name
        modules += Path(spec.origin).parent.rglob("*.py")
    assert len(modules) >= 10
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


@parametrize(
    "argv",
    [
        ["--size", "0"],
        ["--size", str(driver.MAX_INPUT_SIZE + 1)],
        ["--pairs", "0"],
        ["--revision", ""],
    ],
)
def test_invalid_configuration_fails_before_clock_or_json(argv: list[str]) -> None:
    calls: list[None] = []

    def clock() -> int:
        calls.append(None)
        return len(calls)

    stderr = io.StringIO()
    with raises(SystemExit) as error:
        driver.run(argv, io.StringIO(), stderr, clock)
    assert isinstance(error.value, SystemExit)
    assert error.value.code == 2
    assert calls == []
    assert stderr.getvalue()


def test_same_immutable_generated_input_is_deterministic() -> None:
    assert driver.make_input(50, -7) == driver.make_input(50, -7)
    assert driver.make_input(50, 7) != driver.make_input(50, 8)
    values = driver.make_input(50, 7)
    expected = sorted(values)
    for builder in (driver.build_by_repeated_push, driver.build_by_floyd):
        driver.verify_builder(builder, values)
        assert expected == sorted(values)


def test_both_builders_accept_one_shared_seeded_tuple() -> None:
    rng = random.Random(91)
    values = tuple(rng.randrange(-100, 100) for _ in range(20))
    expected = sorted(values)
    driver.verify_builder(driver.build_by_repeated_push, values)
    driver.verify_builder(driver.build_by_floyd, values)
    assert len(expected) == len(values)
