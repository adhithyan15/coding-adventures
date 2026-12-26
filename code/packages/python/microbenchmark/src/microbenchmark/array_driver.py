"""Command-line indexed-array workload used by the VER07 reference experiment."""

import argparse
import json
import platform
import sys
from collections.abc import Callable
from typing import Any

from .collector import Config, collect

ARRAY = [(17 * index + 3) % 251 for index in range(4096)]
ONE_PASS = sum(ARRAY)


def _platform_metadata(host: Any = None) -> tuple[str, str]:  # noqa: ANN401
    """Use interpreter constants without probing the host OS at runtime.

    `platform.system()` and `platform.machine()` may spawn commands, read
    environment variables, or query the registry on some supported hosts.
    `sys.platform` and CPython's `_multiarch` are compile/runtime identifiers;
    implementations without `_multiarch` report the truthful fallback.

    ``host`` is the object those two constants are read from. ``None`` means
    the real ``sys`` module; tests pass a small fake to reach the fallbacks.
    """
    host = sys if host is None else host
    os_name = host.platform
    if not isinstance(os_name, str) or not os_name:
        os_name = "unknown"
    architecture = getattr(host.implementation, "_multiarch", None)
    if not isinstance(architecture, str) or not architecture:
        architecture = "unknown"
    return os_name, architecture


def indexed(batch: int) -> int:
    total = 0
    for _ in range(batch):
        for index in range(len(ARRAY)):
            total += ARRAY[index]
    return total


def iterated(batch: int) -> int:
    total = 0
    for _ in range(batch):
        for value in ARRAY:
            total += value
    return total


def parser() -> argparse.ArgumentParser:
    defaults = Config()
    result = argparse.ArgumentParser(
        description="Compare indexed and native-iteration array traversal."
    )
    result.add_argument("--pairs", type=int, default=defaults.pairs)
    result.add_argument("--confidence", type=int, default=defaults.confidence_percent)
    result.add_argument("--factor", type=float, default=defaults.minimum_factor)
    result.add_argument("--seed", type=int, default=defaults.seed)
    result.add_argument("--target-ns", type=int, default=defaults.target_ns)
    result.add_argument("--max-batch", type=int, default=defaults.max_batch)
    result.add_argument("--revision", default="unknown")
    return result


def main(
    argv: list[str] | None = None,
    *,
    collect_fn: Callable[..., Any] = collect,
    host: Any = None,  # noqa: ANN401
) -> int:
    """Run the array workload and print its JSON report.

    ``collect_fn`` is the measurement collector (a test passes one with a fake
    clock) and ``host`` is passed to :func:`_platform_metadata`.
    """
    args = parser().parse_args(argv)
    config = Config(
        args.pairs,
        args.confidence,
        args.factor,
        args.seed,
        args.target_ns,
        args.max_batch,
    )
    try:
        report = collect_fn(indexed, iterated, ONE_PASS, config)
    except (ValueError, OverflowError) as error:
        parser().error(str(error))
    document = report.to_dict()
    os_name, architecture = _platform_metadata(host)
    document.update(
        {
            "workload": "indexed-array-sum-4096",
            "invocation": [sys.argv[0], *(sys.argv[1:] if argv is None else argv)],
            "revision": args.revision,
            "runtime": platform.python_version(),
            "os": os_name,
            "arch": architecture,
        }
    )
    rendered = json.dumps(document, indent=2, sort_keys=True) + "\n"
    sys.stdout.write(rendered)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
