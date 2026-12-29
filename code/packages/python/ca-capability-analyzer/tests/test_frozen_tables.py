"""No importer can edit a detection table (CLAUDE.md rule 20, issue #24244).

Every table the analyzer consults is a ``frozenset``, a tuple or a
``MappingProxyType``. These tests walk each module's globals, nested values
included, so a table added later as a plain ``list``, ``dict`` or ``set`` fails
here without anyone having to remember to list it.
"""

import importlib
import pkgutil
from collections.abc import Iterator
from types import MappingProxyType

from coding_adventures_test_bootstrap import Suite, raises, register_namespace, run_main

import coding_adventures_ca_capability_analyzer as package
from coding_adventures_ca_capability_analyzer import device, taxonomy, types

# Discovered, not listed, so a new module is checked the day it is added. The
# package itself stands for ``__init__``.
_MODULES = (
    package,
    *(
        importlib.import_module(f"{package.__name__}.{info.name}")
        for info in pkgutil.iter_modules(package.__path__)
    ),
)


def _mutable_values(value: object, path: str) -> Iterator[str]:
    """Yield the path of every mutable container reachable from ``value``.

    A tuple or a proxy is only as frozen as what it holds, so both are walked.
    """
    if isinstance(value, (list, dict, set, bytearray)):
        yield path
    elif isinstance(value, (tuple, frozenset)):
        for index, item in enumerate(value):
            yield from _mutable_values(item, f"{path}[{index}]")
    elif isinstance(value, MappingProxyType):
        for key, item in value.items():
            yield from _mutable_values(item, f"{path}[{key!r}]")


def test_no_module_table_is_mutable() -> None:
    # An empty discovery would pass below without checking anything.
    assert {device, taxonomy, types} <= set(_MODULES)
    found = [
        where
        for module in _MODULES
        for name, value in vars(module).items()
        # Dunders (__builtins__, __annotations__) belong to the interpreter.
        if not name.startswith("__")
        for where in _mutable_values(value, f"{module.__name__}.{name}")
    ]
    assert found == []


def test_the_walk_sees_a_nested_mutable_value() -> None:
    """Negative control: the check above must be able to fail."""
    table = MappingProxyType({"a": ("b", ["c"])})
    assert list(_mutable_values(table, "t")) == ["t['a'][1]"]


def test_mutating_a_detection_table_raises_and_changes_nothing() -> None:
    before = dict(device.DEVICE_MODULES)
    with raises(TypeError):
        device.DEVICE_MODULES["serial"] = ()
    with raises(TypeError):
        del taxonomy.TAXONOMY["fs"]
    with raises(AttributeError):
        taxonomy.DEVICE_CATEGORIES.add("fs")
    with raises(AttributeError):
        types.ALL_CAPABILITIES.clear()
    with raises(AttributeError):
        taxonomy.TAXONOMY["fs"].append("exec")
    assert dict(device.DEVICE_MODULES) == before
    assert "serial" in device.DEVICE_MODULES
    assert taxonomy.is_valid_pair("fs", "read")
    assert not taxonomy.is_valid_pair("fs", "exec")


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(suite, "ca-capability-analyzer/test_frozen_tables", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
